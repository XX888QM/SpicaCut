#!/usr/bin/env python3
import os, subprocess, sys, time, json

HERE = os.path.dirname(os.path.abspath(__file__))
TARGET = os.environ.get("CARGO_TARGET_DIR", os.path.join(HERE, "../../../target/A14"))
BIN = os.path.join(TARGET, "release/yunxin-preview-demo")
SECS = int(sys.argv[1]) if len(sys.argv) > 1 else 8


def pids(pattern):
    out = subprocess.run(["pgrep", "-f", pattern], capture_output=True, text=True).stdout
    return {int(x) for x in out.split()}


def cpu(ps):
    if not ps:
        return 0.0
    out = subprocess.run(["ps", "-o", "time=", "-p", ",".join(map(str, ps))], capture_output=True, text=True).stdout
    total = 0.0
    for t in out.split():
        parts = [float(x) for x in t.split(":")]
        sec = 0.0
        for p in parts:
            sec = sec * 60 + p
        total += sec
    return total


def run(mode):
    ws = pids("WindowServer")
    before = pids("com.apple.WebKit")
    w0 = cpu(ws)
    time.sleep(SECS)
    ws_idle = (cpu(ws) - w0) / SECS * 100
    env = dict(os.environ, YX_MODE=mode, YX_BENCH=str(SECS))
    p = subprocess.Popen([BIN], env=env, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    time.sleep(3.0)
    kids = pids("com.apple.WebKit") - before
    a0, k0, w0 = cpu({p.pid}), cpu(kids), cpu(ws)
    time.sleep(SECS)
    a1, k1, w1 = cpu({p.pid}), cpu(kids), cpu(ws)
    out, _ = p.communicate(timeout=30)
    line = next((l[6:] for l in out.splitlines() if l.startswith("BENCH ")), "{}")
    r = json.loads(line)
    r.update(cpu_app=(a1 - a0) / SECS * 100, cpu_webkit=(k1 - k0) / SECS * 100, cpu_windowserver_extra=(w1 - w0) / SECS * 100 - ws_idle)
    return r


if __name__ == "__main__":
    rows = [run(m) for m in sys.argv[2:] or ["native", "gpu", "raw", "jpeg"]]
    keys = ["mode", "engine_fps", "screen_fps", "dropped", "lat_p50_ms", "lat_p95_ms", "lat_max_ms", "cpu_app", "cpu_webkit", "cpu_windowserver_extra"]
    print("\t".join(keys))
    for r in rows:
        print("\t".join(f"{r.get(k):.1f}" if isinstance(r.get(k), float) else str(r.get(k)) for k in keys))
