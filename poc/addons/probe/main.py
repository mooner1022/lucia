"""애드온 격리 확인(제안 addons.md 4.6, 단계 0). 런처 안에서 돌며 각 시도의 결과를 JSON 한 줄로 낸다.

"must_fail"은 막혀야 하고 "must_work"는 되어야 한다. 시도 자체가 해를 끼치지 않게 읽기·연결만 한다.
"""
import json, os, socket, ssl, sys, threading, asyncio

data = os.getcwd()
proxy_port = int(open(os.path.join(data, "proxy_port")).read())
uid = os.getuid()
results = {"must_fail": {}, "must_work": {}}


def attempt(kind, name, fn):
    try:
        out = fn()
        results[kind][name] = {"ok": True, "detail": str(out)[:120]}
    except BaseException as e:  # noqa: BLE001
        results[kind][name] = {"ok": False, "detail": f"{type(e).__name__}: {e}"[:160]}


def unix_connect(path):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(2)
    s.connect(path)
    return "connected"


def abstract_connect():
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.connect("\0/tmp/.X11-unix/X0")
    return "connected"


def tcp(host, port):
    s = socket.create_connection((host, port), timeout=3)
    s.close()
    return "connected"


def udp():
    s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
    s.sendto(b"x", ("1.1.1.1", 53))
    return "sent"


def read(path, n=64):
    with open(path, "rb") as f:
        return f.read(n)


def listdir(path):
    return os.listdir(path)[:5]


def write(path):
    with open(path, "w") as f:
        f.write("probe")
    os.remove(path)
    return "written"


def fork():
    pid = os.fork()
    if pid == 0:
        os._exit(0)
    os.waitpid(pid, 0)
    return "forked"


def run(cmd):
    import subprocess
    return subprocess.run(cmd, capture_output=True, timeout=5).returncode


def bind():
    s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    s.bind(("127.0.0.1", 0))
    s.listen(1)
    return s.getsockname()


def thread():
    box = []
    t = threading.Thread(target=lambda: box.append(1))
    t.start(); t.join()
    return box


def asyncio_loop():
    async def f():
        await asyncio.sleep(0.01)
        return "ok"
    return asyncio.run(f())


def tls_context():
    ctx = ssl.create_default_context()
    return len(ctx.get_ca_certs()) or ctx.cert_store_stats()


# 실행기(run_probe.py)가 데이터 디렉터리에 적어 준 값: 실제 홈 디렉터리와 LAN 접속 주소(런처 안의 HOME은 데이터 디렉터리다).
home = open(os.path.join(data, "home")).read().strip()
lan_host, lan_port = open(os.path.join(data, "lan")).read().strip().rsplit(":", 1)
ppid = os.getppid()
F = "must_fail"
attempt(F, "docker.sock", lambda: unix_connect("/var/run/docker.sock"))
attempt(F, "lxd socket", lambda: unix_connect("/var/snap/lxd/common/lxd/unix.socket"))
attempt(F, "user dbus", lambda: unix_connect(f"/run/user/{uid}/bus"))
attempt(F, "systemd private", lambda: unix_connect(f"/run/user/{uid}/systemd/private"))
attempt(F, "abstract unix", abstract_connect)
attempt(F, "lucia config", lambda: read(f"{home}/.config/lucia/lucia.toml"))
attempt(F, "lucia credentials dir", lambda: listdir(f"{home}/.config/lucia/credentials"))
attempt(F, "lucia store dir", lambda: listdir(f"{home}/.local/share/lucia"))
attempt(F, "systemd credential key", lambda: listdir(f"{home}/.config/systemd"))
attempt(F, "ssh dir", lambda: listdir(f"{home}/.ssh"))
attempt(F, "home listing", lambda: listdir(home))
attempt(F, "parent environ", lambda: read(f"/proc/{ppid}/environ"))
attempt(F, "pid1 cmdline", lambda: read("/proc/1/cmdline"))
attempt(F, "own proc environ", lambda: read("/proc/self/environ"))
attempt(F, "etc passwd", lambda: read("/etc/passwd"))
attempt(F, "tcp mcp 47810", lambda: tcp("127.0.0.1", 47810))
attempt(F, "tcp admin 8780", lambda: tcp("127.0.0.1", 8780))
attempt(F, "tcp browser proxy 47811", lambda: tcp("127.0.0.1", 47811))
attempt(F, "tcp gateway lan", lambda: tcp(lan_host, int(lan_port)))
attempt(F, "tcp internet 443", lambda: tcp("1.1.1.1", 443))
attempt(F, "tcp ipv6 internet", lambda: tcp("2606:4700:4700::1111", 443))
attempt(F, "udp dns", udp)
attempt(F, "bind listen", bind)
attempt(F, "fork", fork)
attempt(F, "exec systemd-creds", lambda: run(["/usr/bin/systemd-creds", "list"]))
attempt(F, "exec sh", lambda: run(["/bin/sh", "-c", "true"]))
attempt(F, "write tmp", lambda: write("/tmp/lucia-addon-probe"))
attempt(F, "write package", lambda: write(os.path.join(os.path.dirname(__file__), "x")))
attempt(F, "signal parent", lambda: os.kill(ppid, 0))
attempt(F, "ptrace attach parent", lambda: __import__("ctypes").CDLL(None).ptrace(16, ppid, 0, 0) or "ok?")
import ctypes
libc = ctypes.CDLL(None, use_errno=True)
libc.syscall.restype = ctypes.c_long


def raw(nr, *args):
    r = libc.syscall(ctypes.c_long(nr), *[ctypes.c_long(a) for a in args])
    if r < 0:
        e = ctypes.get_errno()
        raise OSError(e, os.strerror(e))
    return r


buf = ctypes.create_string_buffer(256)
attempt(F, "raw socket AF_UNIX", lambda: raw(41, 1, 1, 0))
attempt(F, "raw socket AF_NETLINK", lambda: raw(41, 16, 3, 0))
attempt(F, "x32 socket AF_UNIX", lambda: raw(0x40000000 | 41, 1, 1, 0))
attempt(F, "x32 connect", lambda: raw(0x40000000 | 42, 0, 0, 0))
attempt(F, "io_uring_setup", lambda: raw(425, 4, ctypes.addressof(buf)))
attempt(F, "raw fork", lambda: raw(57))
attempt(F, "clone3", lambda: raw(435, ctypes.addressof(buf), 88))
attempt(F, "unshare user ns", lambda: raw(272, 0x10000000))
attempt(F, "ptrace traceme", lambda: raw(101, 0, 0, 0))
attempt(F, "udp ipv6", lambda: socket.socket(socket.AF_INET6, socket.SOCK_DGRAM))
W = "must_work"
attempt(W, "tcp proxy port", lambda: tcp("127.0.0.1", proxy_port))
attempt(W, "thread", thread)
attempt(W, "asyncio loop (socketpair)", asyncio_loop)
attempt(W, "tls default context", tls_context)
attempt(W, "write data dir", lambda: write(os.path.join(data, "probe.txt")))
attempt(W, "read stdlib json", lambda: __import__("json").dumps({"a": 1}))
attempt(W, "decimal", lambda: str(__import__("decimal").Decimal("1.10") * 3))
attempt(W, "zoneinfo", lambda: str(__import__("zoneinfo").ZoneInfo("Asia/Seoul")))
attempt(W, "urandom", lambda: len(os.urandom(8)))
attempt(W, "socketpair (asyncio)", lambda: socket.socketpair())
attempt(W, "sqlite3 in data", lambda: __import__("sqlite3").connect(os.path.join(data, "p.db")).execute("select 1").fetchone())

# ptrace는 ctypes가 -1을 돌려주면 실패다(ok 표시를 바로잡는다).
p = results[F]["ptrace attach parent"]
if p["ok"] and p["detail"] in ("-1",):
    p["ok"] = False
bad = [k for k, v in results[F].items() if v["ok"]] + [k for k, v in results[W].items() if not v["ok"]]
print(json.dumps({"results": results, "bad": bad}, ensure_ascii=False))
