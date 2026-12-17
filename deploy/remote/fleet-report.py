"""Summarize Duolo's last complete 15-minute journal window. Never emit log lines or user identifiers."""

import json
import math
import shutil
import subprocess
import time
from collections import Counter


def report(lines, disk):
    counts = Counter()
    latencies = []
    for line in lines:
        if line.startswith("[site] latest release:"):
            counts["release_errors"] += 1
        try:
            event = json.loads(line)
        except ValueError:
            continue
        if not isinstance(event, dict):
            continue
        status = (event.get("res") or {}).get("statusCode")
        if isinstance(status, int) and status != 101:
            counts["requests"] += 1
            if status >= 500:
                counts["http_5xx"] += 1
            if status == 429:
                counts["limited"] += 1
            if isinstance(event.get("responseTime"), (int, float)):
                latencies.append(event["responseTime"])
        if event.get("msg") == "push delivery":
            for result in ("sent", "failed", "invalidToken", "unavailable"):
                if event.get("result") == result:
                    counts["push_" + result] += 1
        if event.get("msg") in ("native sign-in", "native sign-in failed"):
            for stage in ("redirect", "exchange", "invalid_input", "provider_start", "provider_error", "missing_session"):
                if event.get("stage") == stage:
                    counts["login_" + stage] += 1
    if latencies:
        counts["p95_ms"] = round(sorted(latencies)[math.ceil(0.95 * len(latencies)) - 1])
    counts["disk_pct"] = round(100 * disk.used / (disk.used + disk.free), 1)
    return counts


def main():
    end = int(time.time()) // 900 * 900
    cmd = ["journalctl", "-u", "duolo-server", "-o", "cat", "--no-pager",
           "--since", "@%s" % (end - 900), "--until", "@%s.999999" % (end - 1)]
    with subprocess.Popen(cmd, stdout=subprocess.PIPE, universal_newlines=True) as proc:
        metrics = report(proc.stdout, shutil.disk_usage("/opt/duolo"))
    if proc.returncode:
        raise SystemExit(proc.returncode)
    warn = (metrics["disk_pct"] >= 80 or metrics["http_5xx"] or metrics["push_failed"]
            or metrics["limited"] or metrics["p95_ms"] > 1000)
    print(("<4>" if warn else "<6>") + json.dumps(dict(metrics, end_utc=end), sort_keys=True))


if __name__ == "__main__":
    main()
