"""Profile a tiny controlled HTTPS article using a fresh offscreen browser child.
Never opens a desktop or public website. Read RSS only from the child this script owns.
"""
from __future__ import annotations

import argparse
import contextlib
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import platform
import shutil
import statistics
import subprocess
import tempfile
import time

from https_fixture import ARTICLE, CSS, OwnedServer, certificates, png


def memory_windows(child):
    if child.poll() is not None:
        raise RuntimeError("The benchmark child has already exited")
    size_t = ctypes.c_size_t

    class Counters(ctypes.Structure):
        _fields_ = [("cb", wintypes.DWORD), ("faults", wintypes.DWORD),
                    ("peak", size_t), ("rss", size_t), ("qp", size_t), ("q", size_t),
                    ("qnp", size_t), ("qn", size_t), ("pagefile", size_t),
                    ("peak_pagefile", size_t), ("private", size_t)]

    open_process = ctypes.WinDLL("kernel32", use_last_error=True).OpenProcess
    close_handle = ctypes.WinDLL("kernel32", use_last_error=True).CloseHandle
    counters = ctypes.WinDLL("psapi", use_last_error=True).GetProcessMemoryInfo
    open_process.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    open_process.restype = wintypes.HANDLE
    close_handle.argtypes = [wintypes.HANDLE]
    counters.argtypes = [wintypes.HANDLE, ctypes.POINTER(Counters), wintypes.DWORD]
    counters.restype = wintypes.BOOL
    handle = open_process(0x410, False, child.pid)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        table = Counters()
        table.cb = ctypes.sizeof(table)
        if not counters(handle, ctypes.byref(table), table.cb):
            raise ctypes.WinError(ctypes.get_last_error())
        return {"rss_bytes": table.rss, "peak_rss_bytes": table.peak,
                "private_commit_bytes": table.private}
    finally:
        close_handle(handle)


def memory(child):
    if os.name == "nt":
        return memory_windows(child)
    if platform.system() == "Linux":
        data = Path(f"/proc/{child.pid}/status").read_text(encoding="ascii")
        d = {words[0].rstrip(":"): int(words[1]) * 1024
             for ln in data.splitlines() if (words := ln.split())
             and words[0] in ("VmRSS:", "VmHWM:")}
        return {"rss_bytes":d["VmRSS"], "peak_rss_bytes":d["VmHWM"]}
    # ps reports KiB. No OS high-water mark is inferred where this observer
    # cannot get one without privileged or desktop-wide process inspection.
    args = ["ps", "-o", "rss=", "-p", str(child.pid)]
    return {"rss_bytes":int(subprocess.check_output(args, text=True).strip()) * 1024}


def wait_for(child, path, seconds=18):
    until = time.perf_counter() + seconds
    while time.perf_counter() < until:
        if path.is_file():
            return time.perf_counter_ns()
        if child.poll() is not None:
            raise RuntimeError(f"Own benchmark child exited {child.returncode} before {path.name}")
        time.sleep(0.004)
    raise RuntimeError(f"Own test child didn't produce {path.name}")


def sample(binary, root, work, fixture, i, isolated):
    out = root / f"sample-{i:02d}"
    out.mkdir()
    fixture.benchmark_path = out
    before = len(fixture.events)
    mode = "--https-isolated-lab-bench" if isolated else "--https-lab-bench"
    command = [str(binary), mode, str(fixture.server_port),
               str(work / "trusted.pem"), str(out)]
    log_path = root / f"sample-{i:02d}.log"
    with log_path.open("w", encoding="utf-8") as log:
        edge = time.perf_counter_ns()
        child = subprocess.Popen(command, cwd=work, stdout=log, stderr=log,
                                 creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0)
        try:
            ready = wait_for(child, out / "ready")
            idle = memory(child)
            (out / "open").touch()
            wait_for(child, out / "first-paint")
            first = memory(child)
            (out / "continue").touch()
            wait_for(child, out / "measured.json")
            end = memory(child)
            (out / "exit").touch()
            if child.wait(timeout=8):
                raise RuntimeError("Benchmark did not close normally")
        except Exception:
            log.flush()
            print(log_path.read_text(encoding="utf-8", errors="replace")[-2200:])
            raise
        finally:
            if child.poll() is None:
                child.terminate()
                try: child.wait(timeout=3)
                except subprocess.TimeoutExpired: child.kill(); child.wait(timeout=3)
    measured = json.loads((out / "measured.json").read_text(encoding="utf-8"))
    if measured.get("isolated_linux_lane") != isolated:
        raise RuntimeError("The benchmark did not use the requested process lane")
    requests = fixture.events[before:]
    if not any(r["path"] == "/benchmark-slow" for r in requests):
        raise RuntimeError("Sample did not reach the own slow TLS handler")
    if sum(r["path"] == "/articles/katakage.html" for r in requests) != 2:
        raise RuntimeError("Sample did not distinguish cold, reload, and cached Back")
    if sum(r["path"] == "/articles/second.html" for r in requests) != 2:
        raise RuntimeError("Both original and replacement tab must load the expected test article")
    cpu_marker = out / "slow-finished"
    if not cpu_marker.is_file():
        raise RuntimeError("Held HTTP handler did not complete")
    slow_ended = int(cpu_marker.read_text(encoding="ascii"))
    second_started = [x["time_ns"] for x in requests if x["path"] == "/articles/second.html"][-1]
    measured["next_request_sent_before_held_first_response"] = second_started < slow_ended
    measured["process_spawn_to_initial_shell_frame_ms"] = (ready-edge)/1e6
    measured["idle"] = idle
    measured["after_first_render"] = first
    measured["after_history_and_cancel"] = end
    return measured


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("binary", type=Path)
    p.add_argument("out", type=Path)
    p.add_argument("--openssl", type=Path)
    p.add_argument("--count", type=int, default=9, choices=range(3, 21), metavar="3..20")
    p.add_argument("--build-label", default="local")
    p.add_argument("--size", choices=("small","medium"), default="small")
    p.add_argument("--isolated-linux", action="store_true")
    opt = p.parse_args()
    if opt.isolated_linux and platform.system() != "Linux":
        p.error("--isolated-linux requires Linux")
    tool = opt.openssl or (Path(path) if (path := shutil.which("openssl")) else None)
    if tool is None:
        raise RuntimeError("Benchmark requires the installed OpenSSL executable")
    openssl, binary, out = tool.resolve(strict=True), opt.binary.resolve(strict=True), opt.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    if any(out.iterdir()):
        raise RuntimeError("Use a fresh benchmark output folder")
    with tempfile.TemporaryDirectory(prefix="katakage-lab-perf-") as raw, contextlib.ExitStack() as stack:
        work = Path(raw)
        certificates(openssl, work)
        foreign = stack.enter_context(OwnedServer(work, "normal", "must-not-connect"))
        fixture = stack.enter_context(OwnedServer(work, "normal", "fixture", foreign.origin))
        if opt.size == "medium":
            fixture.extra_article = "<section><h2>Appendix of synthetic readings</h2>" + "".join(
                f"<p class=reading{i}>Entry {i}. West-facing slopes recorded a steady wind for the morning reading.</p>"
                for i in range(440)
            ) + "</section>"
            fixture.extra_css = "".join(f".reading{i}{{color:#f4eef5;line-height:1.55}}"
                                        for i in range(3100)).encode("ascii")
        results = [sample(binary, out, work, fixture, i, opt.isolated_linux) for i in range(1, opt.count+1)]
        if foreign.connections != 0:
            raise RuntimeError("Measurement contacted the disallowed loopback origin")
    names = [name for name in results[0] if name.endswith("_ms")]
    all_stats = {}

    def summarize(vector):
        return dict(median=round(statistics.median(vector),2), min=round(min(vector),2),
                    max=round(max(vector),2))
    for name in names:
        all_stats[name] = summarize([r[name] for r in results])
    for stage in ("idle", "after_first_render", "after_history_and_cancel"):
        all_stats[stage + "_MiB"] = {key: summarize([r[stage][key]/(1024*1024) for r in results])
                                     for key in results[0][stage]}
    for stage in ("idle", "after_first_render", "after_history_and_cancel"):
        raw = [r.get("owned_network_process_memory", {}).get(stage) for r in results]
        if all(raw):
            all_stats[stage + "_network_process_MiB"] = {
                key: summarize([row[key]/(1024*1024) for row in raw]) for key in raw[0]}
            all_stats[stage + "_sum_processes_MiB"] = {
                key: summarize([(r[stage][key]+w[key])/(1024*1024) for r,w in zip(results,raw)])
                for key in ("rss_bytes", "private_commit_bytes")
                if all(key in r[stage] and key in w for r, w in zip(results, raw))}
    transient_renderer = [r["renderer_peak_rss_at_first_paint_bytes"] for r in results]
    if all(transient_renderer):
        all_stats["renderer_process_peak_rss_at_first_paint_MiB"] = summarize([n/(1024*1024) for n in transient_renderer])
    report = {
        "build_label": opt.build_label,
        "host": {"platform": platform.platform(), "architecture": platform.machine(),
                 "processor": platform.processor(), "logical_cpu_count": os.cpu_count()},
        "conditions": {"runs": opt.count, "process_cold": True, "OS_caches_not_cleared": True,
                       "offscreen_first_party_software": True, "public_web_requests": 0,
                       "connection_is_local_TLS": True,
                       "isolated_linux_lane": opt.isolated_linux,
                       "memory_snapshots_exclude_reaped_one_shot_renderer": opt.isolated_linux,
                       "working_set_sum_can_double_count_shared_pages": True, "test_server_connection_close": True,
                       "page_size": opt.size,
                       "document_bytes": len((ARTICLE.format(foreign=foreign.origin) + fixture.extra_article).encode()),
                       "CSS_bytes": len(CSS + fixture.extra_css), "PNG_bytes": len(png()),
                       "held_response_delay_s": 1.25,
                       "spawn_readiness_observer_sampling_ms": 4,
                       "actual_timer_scheduling_may_increase_sampling_interval": True},
        "next_request_before_held_response_samples": sum(r["next_request_sent_before_held_first_response"] for r in results),
        "stats": all_stats,
        "samples": results,
    }
    (out / "benchmark.json").write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(json.dumps({k:v for k,v in report.items() if k != "samples"},indent=2))


if __name__ == "__main__":
    main()
