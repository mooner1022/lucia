import urllib.request

from lucia_addon import Addon, AddonError

addon = Addon()


@addon.tool("nettest.get")
def get(params, ctx):
    r = addon.http.get(params["url"], timeout=15)
    # urllib을 직접 써도 같은 프록시로 나간다.
    try:
        with urllib.request.urlopen(params["url"], timeout=15) as resp:
            direct = resp.status
    except Exception as e:  # noqa: BLE001
        direct = f"{type(e).__name__}: {e}"
    return {"status": r.status, "head": r.text[:60], "urllib": direct}


addon.run()
