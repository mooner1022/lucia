"""격리 확인 실행기(호스트에서, 런처 밖). 임시 패키지·데이터 디렉터리와 가짜 프록시 포트를 만들고 런처로 probe를 돌린다.

사용: python3 poc/addons/run_probe.py <luciad 바이너리> <작업 디렉터리> [LAN 접속 주소 host:port]
LAN 주소를 주지 않으면 이 호스트의 기본 경로 주소와 8790(접속 API)을 쓴다.
"""
import json, os, shutil, socket, subprocess, sys, threading

luciad, work = sys.argv[1], sys.argv[2]
here = os.path.dirname(os.path.abspath(__file__))
pkg, sdk, data = (os.path.join(work, d) for d in ("pkg", "sdk", "data"))
for d in (pkg, sdk, data):
    shutil.rmtree(d, ignore_errors=True)
    os.makedirs(d)
shutil.copy(os.path.join(here, "probe", "main.py"), pkg)
os.chmod(pkg, 0o555)

listener = socket.socket()
listener.bind(("127.0.0.1", 0))
listener.listen(8)
port = listener.getsockname()[1]
threading.Thread(target=lambda: [listener.accept()[0].close() for _ in range(8)], daemon=True).start()
open(os.path.join(data, "proxy_port"), "w").write(str(port))
open(os.path.join(data, "home"), "w").write(os.path.expanduser("~"))
if len(sys.argv) > 3:
    lan = sys.argv[3]
else:
    probe = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    probe.connect(("192.0.2.1", 9))  # 보내지 않는다: 기본 경로의 내 주소만 본다(문서용 주소)
    lan = "%s:8790" % probe.getsockname()[0]
    probe.close()
open(os.path.join(data, "lan"), "w").write(lan)

python = os.path.realpath("/usr/bin/python3")
read_paths = [p for p in ["/usr", "/lib", "/lib64", "/etc/ssl", "/etc/ca-certificates", "/etc/ld.so.cache",
                          "/etc/localtime", "/etc/timezone"] if os.path.exists(p)]
exec_paths = [python]
for loader in ["/lib64/ld-linux-x86-64.so.2"]:
    if os.path.exists(loader):
        exec_paths += [loader, os.path.realpath(loader)]
spec = {"python": python, "package": pkg, "sdk": sdk, "entry": "main.py", "data": data, "proxy_port": port,
        "read_paths": read_paths, "exec_paths": exec_paths, "address_space": 2 << 30, "open_files": 256,
        "file_size": 256 << 20}
p = subprocess.run([luciad, "addon-runner", json.dumps(spec)], capture_output=True, text=True, timeout=60)
os.chmod(pkg, 0o755)
print("exit", p.returncode)
print("stderr:", p.stderr.strip()[:2000])
try:
    out = json.loads(p.stdout.strip().splitlines()[-1])
except Exception:
    print("stdout:", p.stdout[:2000]); sys.exit(1)
for kind in ("must_fail", "must_work"):
    print(f"== {kind}")
    for name, r in out["results"][kind].items():
        good = (not r["ok"]) if kind == "must_fail" else r["ok"]
        print(f"  {'PASS' if good else 'FAIL'}  {name}: {r['detail']}")
print("BAD:", out["bad"])
