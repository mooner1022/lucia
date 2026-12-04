#!/usr/bin/env bash
# Antigravity CLI(agy) 샌드박스를 만든다(결정 0077 단계 0·4): 하네스가 Antigravity CLI인 다른 에이전트가 도는 곳.
#
# - shell 킷, 작업 공간 없음, 마운트 없음. 에이전트 실행마다 데몬이 VM 안에 실행 디렉터리(지침 파일, MCP 설정)를
#   만들고 실행이 끝나면 지운다. sbx의 gemini 킷은 예전 Gemini CLI라 쓰지 않는다.
# - agy는 호스트가 받는다: 공식 설치 스크립트와 같은 매니페스트에서 바이너리를 받아 sha512를 맞춰 보고
#   (~/.local/lib/lucia/agy/<판>/agy), VM에 복사한다. VM 안 자동 업데이트는 끈다(AGY_CLI_DISABLE_AUTO_UPDATE).
#   새 판으로 바꾸기: $0 --update
# - 인증은 Google 계정 로그인이다(사용자 결정 2026-12-04). sbx는 Google 구독 로그인을 호스트에서 대신하지 못해
#   **로그인 토큰이 이 VM 안의 파일에 남는다**(D-Bus가 없어 agy가 파일 저장을 쓴다). 그래서 이 VM은 따로 두고,
#   네트워크는 agy가 쓰는 Google 주소와 데몬 MCP 포트만 연다. 상주 샌드박스(lucia)에는 이 토큰이 들어가지 않는다.
#   로그인은 만든 뒤 사용자가 한 번 한다(아래 끝의 명령).
#
# 사용: deploy/create-agy-sandbox.sh [--policy-only | --update]
#   LUCIA_AGY_SANDBOX(기본 lucia-agy), LUCIA_AGY_MEMORY(기본 2g), LUCIA_MCP_PORT(기본 47810, 개발 47820)
set -euo pipefail

NAME=${LUCIA_AGY_SANDBOX:-lucia-agy}
MEMORY=${LUCIA_AGY_MEMORY:-2g}
PORT=${LUCIA_MCP_PORT:-47810}
MANIFEST_BASE=https://antigravity-cli-auto-updater-974169037036.us-central1.run.app
CACHE=$HOME/.local/lib/lucia/agy
VM_BIN=/home/agent/.local/bin/agy
# agy가 쓰는 Google 주소(실측, poc/RESULTS.md PM1). 로그인 토큰 교환과 모델 요청.
ALLOW=(oauth2.googleapis.com:443 daily-cloudcode-pa.googleapis.com:443 cloudcode-pa.googleapis.com:443 aicode.googleapis.com:443)
# 헤드리스 실행(-p)이 시작할 때 계정 정보를 묻는 곳. 호스트 전체를 열면 로그인 토큰의 다른 범위(Drive 등)로도 나갈 수
# 있어, 이 두 경로의 GET만 연다(HTTP 규칙, sbx policy allow network --method --path).
HTTP_HOST=www.googleapis.com:443
HTTP_PATHS=(/oauth2/v2/userinfo /oauth2/v3/tokeninfo)

case "$NAME" in
  lucia | lucia-poc | lucia-dev | lucia-browser | lucia-browser-dev | lucia-script | lucia-script-dev | lucia-agent-* | lucia-task-*)
    echo "다른 용도의 샌드박스 이름($NAME)은 쓸 수 없다" >&2
    exit 2
    ;;
esac

socket=$HOME/.local/state/sandboxes/sandboxes/sandboxd/sandboxd.sock
case " $(id -nG) " in
  *" kvm "*) ;;
  *)
    if ! { [[ -S $socket ]] && pgrep -x sbx >/dev/null; }; then
      echo "kvm 그룹이 없는 셸이고 sbx 데몬도 없다. 먼저: sg kvm -c 'sbx ls'" >&2
      exit 2
    fi
    ;;
esac

# 매니페스트의 최신 판을 받아 sha512를 맞춰 본 바이너리의 경로를 찍는다(이미 받았으면 그것).
fetch_agy() {
  local platform=linux_amd64 manifest version url sha512 dir tmp
  [[ $(uname -m) == x86_64 ]] || { echo "x86_64만 다룬다: $(uname -m)" >&2; exit 1; }
  manifest=$(curl -fsSL "$MANIFEST_BASE/manifests/$platform.json")
  read -r version url sha512 < <(python3 -I -c '
import json, sys
m = json.load(sys.stdin)
print(m["version"], m["url"], m["sha512"])' <<<"$manifest")
  [[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "매니페스트의 판이 이상하다: $version" >&2; exit 1; }
  [[ $url == https://storage.googleapis.com/antigravity-public/* ]] || { echo "모르는 내려받기 주소: $url" >&2; exit 1; }
  dir=$CACHE/$version
  if [[ ! -x $dir/agy ]]; then
    mkdir -p "$dir"
    tmp=$(mktemp -d)
    curl -fsSL -o "$tmp/payload" "$url"
    if [[ $(sha512sum "$tmp/payload" | cut -d' ' -f1) != "$sha512" ]]; then
      rm -rf "$tmp"
      echo "agy $version: 체크섬이 매니페스트와 다르다. 설치하지 않는다." >&2
      exit 1
    fi
    case "$url" in
      *.tar.gz) tar -xzf "$tmp/payload" -C "$tmp" antigravity && mv "$tmp/antigravity" "$dir/agy" ;;
      *) mv "$tmp/payload" "$dir/agy" ;;
    esac
    chmod 0755 "$dir/agy"
    rm -rf "$tmp"
  fi
  echo "$dir/agy"
}

install_agy() {
  local bin
  bin=$(fetch_agy)
  sbx exec "$NAME" mkdir -p "$(dirname "$VM_BIN")"
  sbx cp "$bin" "$NAME:$VM_BIN.new"
  sbx exec "$NAME" sh -c "chmod 0755 '$VM_BIN.new' && mv -f '$VM_BIN.new' '$VM_BIN'"
  echo "  agy $(sbx exec "$NAME" "$VM_BIN" --version)"
}

apply_policy() {
  local hosts
  hosts=$(IFS=,; echo "${ALLOW[*]},localhost:$PORT")
  sbx policy allow network --sandbox "$NAME" "$hosts" >/dev/null
  local path
  for path in "${HTTP_PATHS[@]}"; do
    # 같은 규칙이 있으면 sbx가 "Already covered"로 넘어간다(다시 걸어도 겹치지 않는다).
    sbx policy allow network --sandbox "$NAME" "$HTTP_HOST" --method GET --path "$path" >/dev/null
  done
}

check_policy() {
  local target got
  echo "== 확인(열려야 한다)"
  for target in "${ALLOW[@]}" "localhost:$PORT"; do
    got=$({ sbx policy check network "$target" --sandbox "$NAME" || true; } | head -1)
    printf '  %-34s %s\n' "$target" "$got"
    [[ $got == *Allowed* ]] || { echo "예상과 다르다: $target 은(는) 열려야 한다" >&2; exit 1; }
  done
  # HTTP 규칙만 있는 호스트는 "HTTP authorization required"로 나온다(경로·메서드는 요청마다 본다).
  got=$({ sbx policy check network "$HTTP_HOST" --sandbox "$NAME" || true; } | head -1)
  printf '  %-34s %s\n' "$HTTP_HOST" "$got"
  [[ $got == *"HTTP authorization required"* ]] || { echo "예상과 다르다: $HTTP_HOST 은(는) 경로 규칙으로만 열려야 한다" >&2; exit 1; }
  local rules path
  rules=$(sbx policy ls "$NAME" --wide)
  for path in "${HTTP_PATHS[@]}"; do
    grep -Eq "GET +$path +allow .*$HTTP_HOST" <<<"$rules" || { echo "HTTP 규칙이 없다: GET $HTTP_HOST$path" >&2; exit 1; }
    printf '  %-34s %s\n' "GET $path" "허용(HTTP 규칙)"
  done
  echo "== 확인(막혀야 한다)"
  for target in example.com:443 api.anthropic.com:443 storage.googleapis.com:443 play.googleapis.com:443 \
    localhost:47811 localhost:47812 localhost:8780 192.168.0.1:80; do
    got=$({ sbx policy check network "$target" --sandbox "$NAME" || true; } | head -1)
    printf '  %-34s %s\n' "$target" "$got"
    [[ $got == *Denied* ]] || { echo "예상과 다르다: $target 은(는) 막혀야 한다" >&2; exit 1; }
  done
}

login_hint() {
  echo "== 로그인(한 번, 사용자가 직접): 아래를 실행해 'Google OAuth'를 고르고, 찍힌 주소를 브라우저로 열어"
  echo "   로그인한 뒤 받은 코드를 붙여 넣는다. 끝나면 /quit."
  echo "   sbx exec -it -e SSH_CLIENT='127.0.0.1 0 0' -e AGY_CLI_DISABLE_AUTO_UPDATE=true $NAME $VM_BIN"
}

case "${1:-}" in
  --policy-only)
    sbx ls -q | grep -qx "$NAME" || { echo "샌드박스 $NAME 없음" >&2; exit 1; }
    apply_policy
    check_policy
    exit 0
    ;;
  --update)
    sbx ls -q | grep -qx "$NAME" || { echo "샌드박스 $NAME 없음" >&2; exit 1; }
    install_agy
    exit 0
    ;;
esac

if sbx ls -q | grep -qx "$NAME"; then
  echo "샌드박스 $NAME 이미 있음. 다시 만들면 로그인을 다시 해야 한다: sbx rm --force $NAME"
  echo "규칙만 다시 걸려면 $0 --policy-only, agy만 새 판으로 바꾸려면 $0 --update"
  exit 0
fi

sbx create --name "$NAME" --memory "$MEMORY" --skills off --static-mcp none --no-progress \
  -e AGY_CLI_DISABLE_AUTO_UPDATE=true shell
apply_policy
echo "== agy"
install_agy
check_policy
login_hint
