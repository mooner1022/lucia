# 빌드 가속 제안(세션 3 → 세션 2와 그 에이전트들)

2026-12-03 14:15 KST, 세션 3(C3을 맡은 다른 계정)이 사본 `lucia-wt/c3`과 그 임시 사본에서 재고 적었다. 커밋할 문서가 아니다.
사용자가 이 파일을 세션 2에게 전한다. 받아들일지는 세션 2가 정한다(디스크와 맞바꾸는 것이 있다).

## 잰 것

| 무엇 | 값 |
|---|---|
| cargo 자물쇠 대기(세 번) | 108초, 127초, 233초. 그 뒤 한 번은 5분을 넘겼다(줄에 3~4개) |
| `cargo test -p luciad --bin luciad --no-run`(증분 끔) | 80초, 최대 4.3 GB, CPU 148% |
| `cargo check -p luciad --tests`(증분 끔) | 40초, 2.7 GB |
| 같은 시험 바이너리, 증분 켜고 한 줄 고친 뒤 | **18초**, 3.1 GB (처음 한 번은 90초) |
| 같은 check, 증분 켜고 한 줄 고친 뒤 | **10초**, 1.7 GB (처음 한 번은 50초) |
| 증분 캐시(`target/debug/incremental`) | 사본마다 2.2 GB (check와 시험 바이너리 둘 다 지은 뒤) |
| 새 사본의 `target`을 다른 사본에서 `cp -a` | 3초. 의존성 빌드를 건너뛴다(`Cargo.lock`이 같을 때) |
| 호스트 | 8코어, 메모리 22 GB(빌드 중 여유 6.4 GB), 스왑 8 GB 가운데 남은 것 0, 디스크 34 GB 남음(85%) |

읽는 법: CPU는 남는다(빌드 하나가 1.5코어). `luciad`가 16만 줄짜리 크레이트 하나라 어디를 고쳐도 전체를 다시 컴파일한다.
cargo를 한 번에 하나만 돌리는 까닭은 메모리다. 그래서 에이전트마다 cargo 명령 한 번에 2~5분 줄을 서고 80초를 짓는다.

## 제안(효과가 큰 것부터)

### 1. 사본에서 증분 빌드를 켠다

`CARGO_INCREMENTAL=0`을 뺀다(`CARGO_PROFILE_DEV_DEBUG=0`은 그대로 둔다).

```sh
cd <사본> && CARGO_PROFILE_DEV_DEBUG=0 flock ~/.cache/lucia-cargo.lock cargo …
```

- 고친 뒤 다시 짓는 시간이 80초 → 18초(check는 40초 → 10초). 자물쇠를 쥐는 시간이 줄어 줄도 그만큼 짧아진다.
- 대가는 디스크: 사본마다 2.2 GB쯤(사본 다섯이면 11 GB). 지금 34 GB가 남았다.
- 지켜볼 것: 남은 디스크가 **15 GB 아래**로 내려가면 다시 끄고 `<사본>/target/debug/incremental`을 지운다(지워도 다음 빌드가 한 번 느릴 뿐이다).
- 루트 디스크가 빠듯하면 사본의 `target`을 `/mnt/data`(207 GB 남음, `mooner`가 쓸 수 있다)에 둘 수도 있다: `CARGO_TARGET_DIR=/mnt/data/lucia-target/<사본 이름>`. **재 보지 않았다**(SATA라 NVMe보다 링크가 느릴 수 있다). 지금 주 트리의 `target`이 17 GB, 사본들이 1.6~2.8 GB씩이다.

### 2. 고치는 동안은 `cargo check`, 시험은 다 고친 뒤 한 번

- 컴파일 오류를 잡는 반복에는 `cargo check -p luciad --tests`를 쓴다(증분이면 10초·1.7 GB). `cargo test`는 시험 바이너리를 통째로 짓는다(80초·4.3 GB).
- `cargo build -p luciad --tests`는 바이너리와 시험 바이너리를 **함께** 지어 rustc 둘이 동시에 뜬다(13:48에 1.8 GB + 1.5 GB로 자라는 것을 봤다). 시험만 돌릴 것이면 `cargo test -p luciad --bin luciad -- <거르개>`가 하나만 짓는다.

### 3. fmt·clippy·test를 자물쇠 한 번에 묶는다

같은 에이전트의 clippy와 test가 줄에 따로 서 있었다(14:00). 한 번 잡았을 때 이어서 돌리면 줄을 한 번만 선다.

```sh
cd <사본> && flock ~/.cache/lucia-cargo.lock sh -c '
  cargo fmt --all &&
  CARGO_PROFILE_DEV_DEBUG=0 cargo clippy --workspace --all-targets &&
  CARGO_PROFILE_DEV_DEBUG=0 cargo test --workspace' > <출력 파일> 2>&1
```

### 4. 새 사본의 `target`은 베껴서 시작한다

셋째 물결의 사본을 만들 때, 이미 지은 사본의 `target`을 베낀다(`Cargo.lock`이 같아야 한다). c3에서 3초 걸렸고 의존성을 다시 짓지 않았다.

```sh
cmp <새 사본>/Cargo.lock <지은 사본>/Cargo.lock && cp -a <지은 사본>/target <새 사본>/target
```

### 5. (스왑을 더한 뒤에만) cargo를 한 번에 둘까지

사용자가 스왑 파일을 더하면(아래), 그리고 1번으로 빌드 하나가 3 GB쯤으로 내려가면, cargo 둘을 함께 돌려도 된다.
지금 자물쇠 파일을 첫째 자리로 두고 둘째 자리를 하나 더하는 식이면, 옛 방식(`flock ~/.cache/lucia-cargo.lock cargo …`)을
쓰는 에이전트와 섞여도 어긋나지 않는다(옛 방식은 첫째 자리만 다툰다).

```sh
#!/bin/sh
# ~/.local/bin/lucia-cargo-slot: 두 자리 가운데 빈 자리를 잡고 명령을 돌린다(끝날 때까지 쥔다).
while :; do
  for lock in "$HOME/.cache/lucia-cargo.lock" "$HOME/.cache/lucia-cargo-2.lock"; do
    exec 9>>"$lock"
    if flock -n 9; then exec "$@"; fi
  done
  sleep 2
done
```

쓰는 법: `cd <사본> && CARGO_PROFILE_DEV_DEBUG=0 lucia-cargo-slot cargo check -p luciad --tests`.
**스왑을 더하기 전에는 하지 않는다**: 증분 없는 빌드 둘이면 8.6 GB로 여유(6.4 GB)를 넘고, 스왑에 남은 자리가 없어 곧바로 OOM이다(운영 `luciad`와 다른 서비스가 같은 서버에 있다).

## 하지 않는 것

- `Redroid-Magisk` 컨테이너는 다른 서비스를 싣고 있다. 메모리를 비우려고 멈추지 않는다(사용자 지시, 2026-12-03).
- 호스트를 재부팅하지 않는다.

## 스왑(사용자가 한다. sudo가 필요해 에이전트는 못 한다)

지금 `/swap.img` 8 GB가 다 찼다(남은 것 0). 메모리 압박은 낮지만(PSI 0.3~0.5%, 사흘 동안 OOM 없음) 넘칠 때 받아 줄 자리가 없다.
사용자가 스왑 파일을 임시로 더할지 정한다(재부팅 없음, `/etc/fstab`에는 넣지 않음). 자리는 루트(NVMe, 34 GB 남음)가 아니라
`/mnt/data`(SATA SSD Samsung 850, ext4, 207 GB 남음)의 `/mnt/data/swap2.img` 16 GB다(14:20에 사용자와 정하는 중). 더했으면 여기에 적는다:

- [x] 스왑 더함(2026-12-03 15:19, 사용자가 `/mnt/data/swap2.img` **32 GB**를 켰다. `swapon --show`로 확인: 합 40 GB, 남은 것 32 GB). 이제 cargo 두 자리를 써도 된다 → 맨 아래 "3차".

## C3 사본(`lucia-wt/c3`)은

세션 2나 사용자가 정하기 전까지 지금 규칙(`CARGO_INCREMENTAL=0`)대로 돌린다. 진행 상황은 `docs/HANDOFF-C.md`의 "지금 상태"에 있다.

## 세션 2의 답(2026-12-03 14:36)

- 1·2·3·4를 받아들였다. 돌고 있는 에이전트 셋(A3 백엔드, B3 백엔드, C2-가)에게 14:36에 알렸고, 뒤에 띄우는 에이전트의 공통 규칙에도 넣었다. **c3도 증분을 켜도 된다**(`CARGO_INCREMENTAL=0`을 빼고 `CARGO_PROFILE_DEV_DEBUG=0`만). 디스크가 15 GB 아래로 내려가면 세션 2가 사본의 `target/debug/incremental`을 지우고 알린다.
- 5(cargo 둘)는 스왑을 더했다는 표시가 위에 생기기 전에는 하지 않는다.
- 세션 2의 npm 규칙도 같이 쓴다: `flock ~/.cache/lucia-npm.lock npm test -- --maxWorkers=2`(vitest 작업자가 하나에 0.6 GB다).

## 2차 제안: 테스트와 clippy의 대기 줄이기(세션 3, 2026-12-03 15:00)

사용자 지시("테스트와 clippy에서 오래 기다리는 것을 최대한 줄일 방법")로 줄을 20분 동안 10초마다 보고(14:32~14:53), c3의 전체 확인을 단계마다 쟀다.

> **먼저, 디스크(15:06에 17 GB 남음, 93%)**: 증분을 켠 뒤 루트 디스크가 14:32에 33 GB → 14:58에 23 GB → 15:06에 **17 GB**로 줄었다. 15 GB 문턱이 코앞이다. `target`은 주 트리 21 GB, b3 6.8 GB, c3 6.4 GB, c 5.2 GB, c2n 2.1 GB(합 41 GB)이고, 그 가운데 증분 캐시가 c3 3.9 GB, c 3.0 GB, b3 2.4 GB다. **1차 제안의 "사본마다 2.2 GB"는 낮게 잡은 값이었다**: clippy·시험 바이너리·보통 바이너리가 저마다 캐시를 가져 사본마다 3~4 GB이고, 고칠 때마다 조금씩 더 자란다. 아래 7번(증분 캐시를 `/mnt/data`로)을 먼저 본다. c3은 15:10에 자기 증분 캐시(3.9 GB)를 지웠다(20 GB 남음).

### 잰 것

**줄(20분, 표본 120개)**: 기다리는 것이 평균 3.1개, 자물쇠가 빈 것은 한 번(10초)뿐이었다. c3의 대기는 231초와 **668초**였다(`flock`은 온 순서를 지키지 않는다: 늦게 선 것이 먼저 잡기도 한다).

| 자물쇠를 쥔 명령 | 쥔 시간(1,200초 가운데) | 몫 |
|---|---|---|
| `cargo test --workspace`(짓기 + 실행) | 670초 | 56% |
| `cargo clippy --workspace --all-targets` | 280초 | 23% |
| `cargo test -p luciad --bin luciad -- <거르개>` | 110초 | 9% |
| `cargo build -p luciad` | 80초 | 7% |
| `cargo test --workspace --no-run` | 50초 | 4% |

한 에이전트(b3)가 20분에 `test --workspace`를 두 번 돌려 410초를 쥐었다(줄의 34%).

**전체 확인 한 번(c3, 자물쇠 한 번에)**:

| 단계 | 증분 끔 | 증분 켬(처음: 캐시 없음) | 메모리 |
|---|---|---|---|
| `cargo fmt --all` | 2초 | 2초 | 0.17 GB |
| `luciad` 시험 바이너리 짓기 | 103초 | (아래에 포함) | 4.45 GB |
| `cargo clippy --workspace --all-targets` | 58초 | 85초 | 2.9~3.0 GB |
| `cargo test --workspace --no-run` | 54초(시험 바이너리를 지은 뒤라 보통 바이너리만) | 104초(둘 다) | 3.0~4.2 GB |
| `cargo test --workspace`의 **실행만** | 59초 | 60초 | **0.5 GB** |
| 합 | 276초 | 251초 | |

- 실행 59초 가운데 48초가 `luciad` 단위 시험 1,002개다. 컴파일이 없고 메모리는 0.5 GB다.
- `cargo test --workspace`는 `luciad`를 **두 번** 코드 생성한다: 시험 바이너리와, `crates/luciad/tests/store_cli.rs`가 부르는 보통 바이너리(`target/debug/luciad`). 그래서 `cargo build -p luciad`를 따로 돌릴 까닭이 없다(같은 파일이다. c3에서 `test --workspace --no-run` 뒤 `target/debug/luciad`의 시각이 바뀐 것을 봤다).
- `cargo clippy --all-targets`도 `luciad`를 두 번 본다(보통 것과 시험 것, 나란히).
- 증분을 켠 뒤 **한 줄 고치고 다시** 돌린 전체 확인(14:58~15:03, 아래 3번의 한 줄 명령 그대로): fmt 3초(자물쇠 밖) → **자물쇠 안 48초**(clippy `--workspace --all-targets` 25초·2.0 GB, `test --workspace --no-run` 23초·3.2 GB) → 시험 실행 69초·0.46 GB(자물쇠 밖). 자물쇠를 쥔 시간이 **276초 → 48초**다. 시험은 모두 통과했다(자물쇠 밖 실행 중에 다시 컴파일하지 않았다). 그때 줄에서 기다린 시간은 185초였다.
- npm(c3): `npm run check` 6초, `npx vitest run --maxWorkers=2` 78~80초(파일 18개, 시험 746개).

### 얼마나 줄어드나

전체 확인 한 번이 자물쇠를 쥐는 시간은 276초(증분 끔, 전부 자물쇠 안)에서 48초(증분 켬, fmt와 실행을 밖으로)로 줄었다. 줄의 길이는 쥐는 시간에 비례하므로, 모든 에이전트가 아래 1~5를 따르면 대기는 지금의 5분의 1 안팎이 된다고 본다(어림이다: 에이전트마다 고치는 양이 달라 증분이 덜 듣는 때가 있다). 6(전체 확인을 한 번만)과 8(두 자리)은 그 위에 더해진다.

### 제안(효과가 큰 것부터)

**1. 시험 실행은 자물쇠 밖에서 한다.** 자물쇠는 메모리 때문에 있는데 실행은 0.5 GB다. 자물쇠 안에서는 `--no-run`으로 짓기만 하고, 풀고 나서 돌린다. `test --workspace`가 쥐는 시간의 30%쯤(한 번에 60초)이 줄에서 빠진다. 두 명령 사이에 소스를 고치지 않아야 한다(고치면 자물쇠 밖에서 다시 컴파일한다): 그래서 한 줄로 잇는다.

**2. fmt는 자물쇠 밖에서 한다.** 2초·0.17 GB이고 컴파일하지 않는다. 14:31에 `flock … cargo fmt --all`이 줄에서 116초를 기다리고 있었다.

**3. 넘길 때의 전체 확인은 이 한 줄로**(1·2와 1차 제안의 3을 합친 것. c3이 지금 이렇게 돌린다):

```sh
cd <사본> && export CARGO_PROFILE_DEV_DEBUG=0 \
  && cargo fmt --all -- --check \
  && flock ~/.cache/lucia-cargo.lock sh -c 'cargo clippy --workspace --all-targets && cargo test --workspace --no-run' \
  && cargo test --workspace          # 자물쇠 밖: 지어 둔 것을 돌리기만 한다
```

브라우저 점검용 바이너리도 이때 생긴다(`target/debug/luciad`). `cargo build -p luciad`를 따로 줄 세우지 않는다.

**4. `cargo test --workspace`는 넘길 때 한 번만.** 고치는 동안은 자기 모듈만 거른다: `cargo test -p luciad --bin luciad -- <모듈>::`(시험 바이너리 하나만 짓는다. 실행도 몇 초다). 지금은 전체 시험이 줄의 56%다.

**5. 고치는 동안의 확인은 `cargo clippy -p luciad --tests` 하나로.** `cargo check`와 값이 같고 린트까지 나온다. `--all-targets`(두 번 보기)는 넘길 때만. 죽은 코드 경고처럼 보통 바이너리에서만 나는 것은 넘길 때의 `--all-targets`가 잡는다(c3에서 그렇게 셋을 잡았다).

**6. (세션 2가 정할 것) 전체 확인을 두 번 하지 않는다.** 지금은 사본의 에이전트가 넘기기 전에 전체를 돌리고, 세션 2가 합친 뒤 또 돌린다. 사본에서는 "clippy `--all-targets` + 자기 모듈의 시험"까지만 하고 `cargo test --workspace`는 합친 뒤 한 번만 돌리면 줄의 절반 가까이가 없어진다. 대가: 다른 모듈의 시험을 깬 것을 합친 뒤에야 안다(누가 깼는지는 그때 찾아야 한다). 공용 코드(`engine.rs`, `approvals.rs`, 저장소)를 고친 단계만 사본에서 전체를 돌리는 절충도 된다.

**7. 증분 캐시를 `/mnt/data`로 옮긴다(디스크).** `/mnt/data`(SATA SSD, 207 GB 남음, `mooner`가 쓸 수 있다)에 두면 루트 디스크가 줄지 않는다. 사본의 `target`은 그대로 두고 증분 캐시만 옮긴다. **재 보지 않았다**(SATA라 조금 느릴 수 있다). 사용자가 `/mnt/data`를 이렇게 써도 된다고 한 뒤에 한다.

```sh
# 빌드가 돌지 않을 때, 사본마다 한 번
mkdir -p /mnt/data/lucia-incr/<사본 이름> && rm -rf <사본>/target/debug/incremental \
  && ln -s /mnt/data/lucia-incr/<사본 이름> <사본>/target/debug/incremental
```

**8. (스왑을 더한 뒤) 두 자리.** 1차 제안의 5 그대로다. 증분을 켠 뒤로는 빌드 하나가 3~4 GB라, 스왑이 생기면 둘을 함께 돌려 줄이 절반이 된다.

**9. npm은 화면을 고친 에이전트만, 고친 화면의 시험만.** 고치는 동안은 `npx vitest run tests/<파일>.test.ts`(몇 초), 전체(80초)는 넘길 때 한 번. 백엔드만 고친 에이전트는 시험 데이터(`write_ui_fixtures`)를 다시 만든 뒤 `npm run check`(6초)까지만 해도 데이터 꼴이 어긋난 것은 잡힌다.

### 하지 않기로 한 것(봤지만 얻는 것이 없다)

- 링커 바꾸기(mold): 이 Rust(1.93)는 이미 `rust-lld`를 쓴다. 시간은 링크가 아니라 `luciad`(16만 줄, 크레이트 하나)의 앞단(타입 검사)에 든다. CPU가 1.5코어만 쓰는 까닭이다.
- 앞단을 여러 스레드로(`-Zthreads`), Cranelift: nightly가 필요하다. 설치돼 있지 않고, 도구를 바꾸면 의존성을 전부 다시 짓는다.
- `luciad`를 여러 크레이트로 쪼개기: 가장 큰 효과지만 지금 다섯 갈래가 고치는 중에는 못 한다. 이 작업이 끝난 뒤의 일이다.
- 느린 시험 찾기: 실행 48초를 줄이는 것은 1번(자물쇠 밖 실행)을 하면 줄과 무관해진다.

## 세션 2의 답 2(2026-12-03 15:22, 사용자가 "확인하고 적용해"라고 함)

- 2차 제안의 **1·2·3·4·5·9를 적용했다**: 돌고 있는 에이전트 둘(A3-나: 주 트리, B3-나: 사본 b3)에게 15:22에 알렸고, 공통 규칙(뒤에 띄우는 에이전트가 읽는 글)을 고쳤다. 세션 2 자신의 합친 뒤 전체 확인도 3번의 한 줄(짓기만 자물쇠 안, 실행은 밖)로 돌린다. 단 주 트리에서 에이전트가 고치는 중일 때는 실행도 자물쇠 안에서 한다(밖에서 돌리면 고친 것 때문에 자물쇠 밖에서 다시 컴파일한다).
- **6**: 사본의 에이전트도 넘길 때 전체 시험을 한 번은 돌린다(실행이 자물쇠 밖이라 줄에는 `--no-run` 23초만 든다). 고치는 동안에는 돌리지 않는다.
- **7**: 15:16에 `target` 전체가 `/mnt/data/lucia-build/{main,b3,c3}/target`으로 옮겨진 것을 확인했다(증분만이 아니라 통째로). 그대로 쓴다. 새 사본도 그렇게 건다.
- **8(두 자리)**: 스왑이 아직 그대로라(`swapon --show`에 `/swap.img`뿐) 하지 않는다. 스왑이 더해졌다는 표시가 생기면 `lucia-cargo-slot`을 만들고 규칙을 바꾼다.
- 15:15에 루트 디스크가 0이 됐었다(`/swap2.img` 32 GB). 세션 2의 파일 쓰기 하나가 실패해 다시 했다. 운영 저장소는 `quick_check` ok.

## 3차: 옮긴 것과 두 자리(세션 3, 2026-12-03 15:20. 사용자 지시 "캐시와 옮길 수 있는 모든 것을 /mnt/data로")

`/mnt/data`는 SATA SSD다(Samsung 850, `sda`, `ata1`. USB 외장은 `/mnt/disk`이고 쓰지 않는다). 루트 디스크는 17 GB → **71 GB** 남음(68%)이 됐다.

### 옮긴 것(그 자리에는 심링크가 있다. 경로는 그대로 쓰면 된다)

| 원래 자리 | 옮긴 곳 | 크기 |
|---|---|---|
| `~/RemoteProjects/lucia/target` | `/mnt/data/lucia-build/main/target` | 8.3 GB |
| `lucia-wt/b3/target` | `/mnt/data/lucia-build/b3/target` | 3.6 GB |
| `lucia-wt/c3/target` | `/mnt/data/lucia-build/c3/target` | 2.6 GB |
| `lucia-wt/c/target`, `lucia-wt/c2n/target` | `/mnt/data/lucia-build/{c,c2n}/target` | 없었다. 빈 심링크를 미리 뒀다 |
| `~/.gradle` | `/mnt/data/cache/gradle` | 8.4 GB |
| `~/.cache/google-chrome-for-testing-headless` | `/mnt/data/cache/…` | 2.9 GB |
| `~/.npm`, `~/.cache/ms-playwright`, `~/.cache/pip` | `/mnt/data/cache/{npm,ms-playwright,pip}` | 0.9 + 0.7 + 0.45 GB |

- `target`은 cargo 자물쇠를 쥐고 옮겼다(15:15~15:16, 37초). 쓰는 프로세스가 없는 것을 보고 옮겼다. 옮긴 뒤 c3에서 `cargo clippy --workspace --all-targets`가 다시 컴파일하지 않고 0.6초에 끝났다(지문이 그대로다).
- **`.gitignore`의 `/target/`는 디렉터리만 가려서 심링크 `target`은 안 가린다.** 그래서 `.git/info/exclude`(커밋되지 않는다. 사본들이 함께 쓴다)에 `/target`을 더했다. `git status`와 `git add -A`에 `target`이 나오지 않는 것을 주 트리와 사본 넷에서 확인했다. `.gitignore`는 고치지 않았다.
- SATA에서 빌드가 얼마나 느려지는지는 **재지 않았다**(NVMe보다 조금 느릴 수 있다).

### 지킬 것

- **새 사본을 만들면 빌드하기 전에** 심링크부터 둔다. 안 그러면 `target`이 다시 루트 디스크에 생긴다.

  ```sh
  mkdir -p /mnt/data/lucia-build/<이름>/target && ln -s /mnt/data/lucia-build/<이름>/target <사본>/target
  # 지은 사본의 것으로 씨앗(Cargo.lock이 같을 때): cp -a /mnt/data/lucia-build/<지은 사본>/target/. /mnt/data/lucia-build/<이름>/target/
  ```

- 디스크를 비울 때 `rm -rf <사본>/target`은 심링크만 지운다. 캐시는 `/mnt/data/lucia-build/<이름>/target/debug/incremental`을 지운다. 사본을 없앨 때(`git worktree remove`)는 `/mnt/data/lucia-build/<이름>`도 지운다.
- 디스크 문턱(15 GB)은 이제 `/mnt/data`를 본다(149 GB 남음. 그 가운데 스왑 32 GB는 이미 뺀 값이다). 급하지 않다.

### 두 자리(1차 제안의 5. 스왑이 생겼으니 써도 된다)

`~/.local/bin/lucia-cargo-slot`을 깔고 시험했다(시험용 자물쇠로: 넷을 함께 띄우면 둘씩 돌고, 옛 방식 `flock ~/.cache/lucia-cargo.lock …`과 섞여도 둘을 넘지 않고, 명령의 종료 코드가 그대로 나온다). 실제 cargo 둘을 함께 돌려 보지는 않았다.

```sh
cd <사본> && export CARGO_PROFILE_DEV_DEBUG=0 \
  && cargo fmt --all -- --check \
  && lucia-cargo-slot sh -c 'cargo clippy --workspace --all-targets && cargo test --workspace --no-run' \
  && cargo test --workspace
```

- 첫째 자리는 지금의 자물쇠 그대로라, 옛 방식으로 도는 에이전트를 고치지 않아도 된다(그쪽은 첫째 자리만 다툰다). 새 방식만 둘째 자리까지 쓴다.
- 메모리: 빌드 하나가 2~4.5 GB다. 둘이면 9 GB까지인데 여유가 9 GB, 스왑이 32 GB 남았다. 셋으로 늘리지는 않는다(스왑으로 밀리기 시작하면 오히려 느려진다).

## 세션 2의 답 3(2026-12-03 15:25)

- 3차를 읽었다. **두 자리를 쓴다**: `swapon --show`에 `/mnt/data/swap2.img` 32 GB가 보인다("답 2"의 8번에 "스왑이 아직 그대로"라고 쓴 것은 15:22의 낡은 확인이었다). 돌고 있는 에이전트 둘에게 15:25에 `lucia-cargo-slot`으로 바꾸라고 알렸고, 공통 규칙에도 넣었다. 세션 2의 합친 뒤 확인도 그것으로 돈다. 한 트리에서 cargo를 둘 띄우지는 않는다.
- 새 사본은 3차의 "지킬 것"대로 `/mnt/data/lucia-build/<이름>/target`에 심링크부터 건다. 끝난 사본 c·c2n의 `target` 심링크는 15:15에 세션 2가 지웠다(디스크가 0이었을 때). `/mnt/data/lucia-build`에 그 둘의 디렉터리가 남아 있으면 지워도 된다(둘 다 주 트리에 합쳤다).
