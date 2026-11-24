# Code mode 훅 중계(결정 0070). 데몬이 프로그램 하나마다 상주 VM에서 띄운다(plugin이 아니라 데몬의 코드다).
# 표준 입력의 한 줄 {"id", "event"}마다 plugin의 hooks.json에서 PreToolUse 훅 가운데 도구 이름에 맞는 것을
# Claude Code처럼 돌리고(sh -c, 표준 입력은 훅 입력 JSON, CLAUDE_PLUGIN_ROOT), 결과를 그대로 한 줄로 돌려준다.
# 판단(통과·거부·훅 실패·훅 미완료)은 데몬이 한다. 요청마다 스레드 하나라, 승인을 기다리는 훅이 다른 호출을 막지 않는다.
import json
import os
import re
import subprocess
import sys
import threading

ROOT = sys.argv[1]
OUT = threading.Lock()


def reply(obj):
    line = json.dumps(obj, ensure_ascii=False)
    with OUT:
        sys.stdout.write(line + "\n")
        sys.stdout.flush()


def matches(matcher, name):
    if matcher in (None, "", "*"):
        return True
    try:
        return re.fullmatch(matcher, name) is not None
    except re.error:
        return matcher == name


def hooks_for(name):
    with open(os.path.join(ROOT, "hooks", "hooks.json"), encoding="utf-8") as f:
        config = json.load(f)
    found = []
    for group in (config.get("hooks") or {}).get("PreToolUse") or []:
        if not matches(group.get("matcher"), name):
            continue
        for hook in group.get("hooks") or []:
            if hook.get("type") == "command":
                found.append(hook)
    return found


def run_one(hook, event):
    command = hook.get("command") or ""
    timeout = hook.get("timeout") or 60
    result = {"command": command, "timeout": timeout, "on_failure": hook.get("onFailure") or ""}
    env = dict(os.environ)
    env["CLAUDE_PLUGIN_ROOT"] = ROOT
    env["CLAUDE_PROJECT_DIR"] = event.get("cwd") or os.getcwd()
    try:
        done = subprocess.run(
            ["sh", "-c", command], input=json.dumps(event).encode(), capture_output=True,
            timeout=timeout, env=env, cwd=event.get("cwd") or None,
        )
        result.update(exit=done.returncode, stdout=done.stdout.decode(errors="replace")[-20000:],
                      stderr=done.stderr.decode(errors="replace")[-20000:])
    except subprocess.TimeoutExpired:
        result["timed_out"] = True
    except Exception as error:  # noqa: BLE001 - 시작하지 못한 것도 결과로 돌려준다(데몬이 거부한다)
        result["error"] = str(error)
    return result


def handle(request):
    rid = request.get("id")
    event = request.get("event") or {}
    try:
        hooks = hooks_for(event.get("tool_name") or "")
    except Exception as error:  # noqa: BLE001
        reply({"id": rid, "error": "hooks.json을 읽지 못했다: " + str(error)})
        return
    reply({"id": rid, "results": [run_one(h, event) for h in hooks]})


def main():
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        try:
            request = json.loads(line)
        except Exception:  # noqa: BLE001
            continue
        threading.Thread(target=handle, args=(request,), daemon=True).start()


main()
