#!/usr/bin/env -S uv run --quiet --script
# /// script
# requires-python = ">=3.9"
# dependencies = ["rich>=13"]
# ///
"""Terminal dashboard of Claude Code sessions on this machine and their context usage.

Reads only local files Claude Code already writes:
  ~/.claude/sessions/<pid>.json              registry of running sessions
  ~/.claude/projects/<cwd-slug>/<id>.jsonl   session transcripts with API usage

Context in use = input + cache-write + cache-read tokens of the session's most
recent main-chain API response, which is what the model saw on its last turn.

Keys: ↑/↓ or j/k select · s sort · c show/hide closed · q quit

Run: python3 dashboard.py   (needs rich)   or   ./dashboard.py   (uv installs rich)
"""

import argparse
import glob
import json
import os
import queue
import select
import sys
import threading
import time
from datetime import datetime, timezone
from pathlib import Path

CLAUDE_DIR = Path(os.environ.get("CLAUDE_CONFIG_DIR", Path.home() / ".claude"))
SESSIONS_DIR = CLAUDE_DIR / "sessions"
PROJECTS_DIR = CLAUDE_DIR / "projects"
HISTORY = 48

# ───────────────────────────── data ─────────────────────────────


class Transcript:
    """Incrementally parsed transcript: each poll reads only the bytes appended since the last."""

    def __init__(self, path):
        self.path = path
        self.offset = 0
        self.partial = b""
        self.seen = set()
        self.context = 0
        self.last_usage = {}
        self.history = []
        self.model = None
        self.requested_model = None
        self.last_ts = None
        self.title = None
        self.cwd = None
        self.branch = None
        self.turns = 0
        self.compactions = 0
        self.compacted_since_last = False
        self.totals = {"input": 0, "cache_write": 0, "cache_read": 0, "output": 0}

    def update(self):
        try:
            size = os.path.getsize(self.path)
        except OSError:
            return
        if size < self.offset:  # rewritten: start over
            self.__init__(self.path)
        if size == self.offset:
            return
        with open(self.path, "rb") as f:
            f.seek(self.offset)
            chunk = f.read(size - self.offset)
        self.offset = size
        lines = (self.partial + chunk).split(b"\n")
        self.partial = lines.pop()
        for line in lines:
            if line.strip():
                try:
                    self._ingest(json.loads(line))
                except (ValueError, TypeError, AttributeError):
                    pass

    def _ingest(self, rec):
        kind = rec.get("type")
        if kind == "ai-title":
            self.title = rec.get("aiTitle") or self.title
        elif kind == "system" and rec.get("subtype") == "compact_boundary":
            self.compacted_since_last = True
            self.compactions += 1
        elif kind == "user" and not rec.get("isSidechain") and not rec.get("isMeta"):
            content = (rec.get("message") or {}).get("content")
            if isinstance(content, str) or (
                isinstance(content, list) and any(isinstance(b, dict) and b.get("type") == "text" for b in content)
            ):
                self.turns += 1
        elif kind == "assistant":
            msg = rec.get("message") or {}
            usage = msg.get("usage")
            if not usage:
                return
            self.cwd = rec.get("cwd") or self.cwd
            self.branch = rec.get("gitBranch") or self.branch
            self.last_ts = rec.get("timestamp") or self.last_ts
            # One API response is written as several records (one per content block); count it once.
            key = msg.get("id") or rec.get("requestId") or rec.get("uuid")
            if key in self.seen:
                return
            self.seen.add(key)
            inp = usage.get("input_tokens") or 0
            cw = usage.get("cache_creation_input_tokens") or 0
            cr = usage.get("cache_read_input_tokens") or 0
            out = usage.get("output_tokens") or 0
            self.totals["input"] += inp
            self.totals["cache_write"] += cw
            self.totals["cache_read"] += cr
            self.totals["output"] += out
            if not rec.get("isSidechain"):
                self.context = inp + cw + cr
                self.last_usage = {"input": inp, "cache_write": cw, "cache_read": cr, "output": out}
                self.history.append(self.context)
                del self.history[:-HISTORY]
                self.model = msg.get("model") or self.model
                self.requested_model = rec.get("requestedModel") or self.requested_model
                self.compacted_since_last = False


_cache = {}


def transcript(path):
    t = _cache.get(path)
    if t is None:
        t = _cache[path] = Transcript(path)
    t.update()
    return t


def pid_alive(pid):
    try:
        os.kill(pid, 0)
        return True
    except ProcessLookupError:
        return False
    except PermissionError:
        return True


def live_registry():
    out = {}
    for f in glob.glob(str(SESSIONS_DIR / "*.json")):
        try:
            with open(f) as fh:
                d = json.load(fh)
        except (OSError, ValueError):
            continue
        sid, pid = d.get("sessionId"), d.get("pid")
        if sid and isinstance(pid, int) and pid_alive(pid):
            out[sid] = d
    return out


def find_transcript(session_id):
    hits = glob.glob(str(PROJECTS_DIR / "*" / f"{session_id}.jsonl"))
    return max(hits, key=os.path.getmtime) if hits else None


def subagent_totals(main_path):
    totals = {"input": 0, "cache_write": 0, "cache_read": 0, "output": 0}
    count = 0
    for p in glob.glob(main_path[: -len(".jsonl")] + "/subagents/**/*.jsonl", recursive=True):
        t = transcript(p)
        count += 1
        for k in totals:
            totals[k] += t.totals[k]
    return count, totals


def window_for(t, default):
    rm = (t.requested_model or "") + (t.model or "")
    if "[1m]" in rm or t.context > default:
        return max(default, 1_000_000)
    return default


def snapshot(args):
    live = live_registry()
    paths = {}
    for sid in live:
        p = find_transcript(sid)
        if p:
            paths[sid] = p
    cutoff = time.time() - args.recent_hours * 3600
    for p in glob.glob(str(PROJECTS_DIR / "*" / "*.jsonl")):
        sid = Path(p).stem
        if sid not in paths and os.path.getmtime(p) >= cutoff:
            paths[sid] = p
    for sid in live:
        paths.setdefault(sid, None)  # running but nothing sent yet

    rows = []
    for sid, p in paths.items():
        t = transcript(p) if p else Transcript(None)
        if p and not t.seen and sid not in live:
            continue  # empty, closed sessions
        reg = live.get(sid, {})
        sub_count, sub = subagent_totals(p) if p else (0, dict(t.totals))
        rows.append({
            "id": sid,
            "name": reg.get("name") or t.title or sid[:8],
            "title": t.title,
            "cwd": reg.get("cwd") or t.cwd,
            "branch": t.branch,
            "live": sid in live,
            "status": (reg.get("status") or "idle") if sid in live else "closed",
            "pid": reg.get("pid"),
            "entrypoint": reg.get("entrypoint"),
            "version": reg.get("version"),
            "model": t.model,
            "context": t.context,
            "last_usage": t.last_usage,
            "history": list(t.history),
            "window": window_for(t, args.window),
            "compacted": t.compacted_since_last,
            "compactions": t.compactions,
            "turns": t.turns,
            "api_calls": len(t.seen),
            "totals": dict(t.totals),
            "subagents": sub_count,
            "subagent_totals": sub,
            "last_activity": t.last_ts,
            "mtime": os.path.getmtime(p) if p else (reg.get("startedAt") or 0) / 1000,
        })
    return {"generated_at": time.time(), "claude_dir": str(CLAUDE_DIR), "sessions": rows}


# ───────────────────────────── view ─────────────────────────────

SPIN = "⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏"
SPARK = " ▁▂▃▄▅▆▇█"
SORTS = [
    ("recent", lambda r: (not r["live"], -r["mtime"])),
    ("context %", lambda r: (not r["live"], -(r["context"] / r["window"] if r["window"] else 0))),
    ("output", lambda r: -(r["totals"]["output"] + r["subagent_totals"]["output"])),
]


def fmt(n):
    if n >= 1e6:
        return f"{n / 1e6:.2f}".rstrip("0").rstrip(".") + "M"
    if n >= 1e4:
        return f"{n / 1e3:.0f}k"
    if n >= 1e3:
        return f"{n / 1e3:.1f}k"
    return str(n)


def ago(ts):
    if not ts:
        return "—"
    try:
        s = (datetime.now(timezone.utc) - datetime.fromisoformat(ts.replace("Z", "+00:00"))).total_seconds()
    except ValueError:
        return "—"
    s = max(0, s)
    if s < 60:
        return f"{int(s)}s"
    if s < 3600:
        return f"{int(s // 60)}m"
    if s < 86400:
        return f"{int(s // 3600)}h"
    return f"{int(s // 86400)}d"


def level_style(p):
    return "red" if p >= 0.85 else "yellow" if p >= 0.6 else "green"


def short_path(p):
    if not p:
        return ""
    home = str(Path.home())
    return "~" + p[len(home):] if p.startswith(home) else p


def build_view(snap, state, tick, width=160):
    from rich import box
    from rich.console import Group
    from rich.layout import Layout
    from rich.panel import Panel
    from rich.table import Table
    from rich.text import Text

    def bar(p, width):
        filled = round(min(1.0, p) * width)
        t = Text()
        t.append("━" * filled, style=level_style(p))
        t.append("━" * (width - filled), style="grey30")
        return t

    def spark(values, window, width, pad=True):
        values = values[-width:]
        t = Text(" " * (width - len(values)) if pad else "")
        for v in values:
            p = v / window if window else 0
            t.append(SPARK[max(1, min(8, round(p * 8)))], style=level_style(p))
        return t

    def status_cell(r):
        st = r["status"]
        if st == "busy":
            return Text(f"{SPIN[tick % len(SPIN)]} busy", style="bold dodger_blue1")
        if st == "closed":
            return Text("○ closed", style="grey50")
        return Text(f"● {st}", style="green")

    all_rows = snap["sessions"]
    rows = sorted(all_rows if state["show_closed"] else [r for r in all_rows if r["live"]], key=SORTS[state["sort"]][1])
    ids = [r["id"] for r in rows]
    if state["selected"] not in ids:
        state["selected"] = ids[0] if ids else None
    sel = next((r for r in rows if r["id"] == state["selected"]), None)
    live = [r for r in all_rows if r["live"]]

    # header
    def stat(label, value, style="bold"):
        return Text.assemble((value, style), "  ", (label, "grey62"))

    held = sum(r["context"] for r in live)
    out_all = sum(r["totals"]["output"] + r["subagent_totals"]["output"] for r in all_rows)
    hottest = max(live, key=lambda r: r["context"] / r["window"] if r["window"] else 0, default=None)
    cells = [
        stat("running", str(len(live))),
        stat("busy", str(sum(r["status"] == "busy" for r in live)), "bold dodger_blue1"),
        stat("context held", fmt(held)),
        stat("output", fmt(out_all)),
    ]
    if hottest and hottest["window"]:
        hp = hottest["context"] / hottest["window"]
        cells.append(Text.assemble((f"{hp * 100:.0f}%", "bold " + level_style(hp)), "  ", ("fullest: ", "grey62"),
                                   (hottest["name"], "")))
    stats = Table.grid(expand=True, padding=(0, 3))
    for i in range(len(cells)):
        stats.add_column(no_wrap=True, overflow="ellipsis", ratio=1 if i == len(cells) - 1 else None)
    stats.add_row(*cells)
    header = Panel(
        stats,
        title=Text.assemble(("◆ ", "orange3"), ("Claude Code sessions", "bold")),
        title_align="left",
        subtitle=Text(f"{short_path(snap['claude_dir'])} · {datetime.now():%H:%M:%S}", style="grey50"),
        subtitle_align="right",
        border_style="grey35",
        box=box.ROUNDED,
        padding=(0, 1),
    )

    # session table
    table = Table(box=box.SIMPLE_HEAD, expand=True, header_style="grey62", pad_edge=False, show_edge=False)
    show_trend, show_cache, show_agents = width >= 110, width >= 130, width >= 95
    bar_w = 14 if width >= 110 else 8
    table.add_column("", width=1, no_wrap=True)
    table.add_column("Session", ratio=1, min_width=18, no_wrap=True, overflow="ellipsis")
    table.add_column("Status", width=8, no_wrap=True)
    show_window = width >= 100
    table.add_column("Context", width=bar_w + (17 if show_window else 11), no_wrap=True)
    if show_trend:
        table.add_column("Trend", width=16, no_wrap=True)
    table.add_column("Output", justify="right", width=7)
    if show_cache:
        table.add_column("Cache rd", justify="right", width=8)
    if show_agents:
        table.add_column("Agents", justify="right", width=6)
    table.add_column("Last", justify="right", width=4)
    for r in rows:
        p = r["context"] / r["window"] if r["window"] else 0
        is_sel = r["id"] == state["selected"]
        dim = "" if r["live"] else "grey50"
        name = Text(r["name"], style=("bold " if r["live"] else "") + dim)
        if r["cwd"] and Path(r["cwd"]).name not in r["name"]:
            name.append(f"  {Path(r['cwd']).name}", style="grey46")
        ctx = bar(p, bar_w)
        ctx.append(f" {fmt(r['context']):>5}", style="bold" if r["live"] else dim)
        if show_window:
            ctx.append(f"/{fmt(r['window']):<4}", style="grey50")
        ctx.append(f" {p * 100:3.0f}%", style=level_style(p) if r["live"] else dim)
        if r["compacted"]:
            ctx = Text("compacted · next turn", style="italic grey62")
        cells = [Text("▌", style="orange3") if is_sel else "", name, status_cell(r), ctx]
        if show_trend:
            cells.append(spark(r["history"], r["window"], 16))
        cells.append(Text(fmt(r["totals"]["output"]), style=dim))
        if show_cache:
            cells.append(Text(fmt(r["totals"]["cache_read"]), style=dim))
        if show_agents:
            cells.append(Text(str(r["subagents"]) if r["subagents"] else "·", style=dim or "grey62"))
        cells.append(Text(ago(r["last_activity"]), style="grey62"))
        table.add_row(*cells, style="on grey15" if is_sel else None)
    if not rows:
        table.add_row("", Text("No sessions found.", style="grey50"), *[""] * (len(table.columns) - 2))
    sessions = Panel(table, border_style="grey35", box=box.ROUNDED, padding=(0, 1),
                     title=Text(f"{len(rows)} sessions · sorted by {SORTS[state['sort']][0]}", style="grey62"),
                     title_align="left")

    # detail pane
    if sel:
        p = sel["context"] / sel["window"] if sel["window"] else 0
        lu = sel["last_usage"] or {"input": 0, "cache_write": 0, "cache_read": 0, "output": 0}
        info = Table.grid(padding=(0, 2))
        info.add_column(style="grey62", no_wrap=True)
        info.add_column(overflow="fold")
        info.add_row("id", Text(sel["id"], overflow="ellipsis", no_wrap=True))
        info.add_row("folder", Text.assemble(short_path(sel["cwd"]) or "—", (f"  ({sel['branch']})" if sel["branch"] else "", "grey50")))
        info.add_row("model", f"{sel['model'] or '—'}" + (f"   ·   v{sel['version']}" if sel["version"] else ""))
        info.add_row("process", f"pid {sel['pid']} · {sel['entrypoint']}" if sel["pid"] else "not running")
        info.add_row("activity", f"{sel['turns']} prompts · {sel['api_calls']} API calls · {sel['compactions']} compacted")

        ctx_tbl = Table.grid(padding=(0, 2))
        ctx_tbl.add_column(style="grey62", no_wrap=True)
        ctx_tbl.add_column(justify="right")
        ctx_tbl.add_column(no_wrap=True)
        ctx_tbl.add_row("context", Text(fmt(sel["context"]), style="bold"),
                        Text.assemble(bar(p, 24), (f" {p * 100:.1f}% of {fmt(sel['window'])}", level_style(p))))
        ctx_tbl.add_row("  cached", fmt(lu["cache_read"]), Text("read from cache last turn", style="grey50"))
        ctx_tbl.add_row("  new", fmt(lu["input"] + lu["cache_write"]), Text("added last turn", style="grey50"))
        t, s = sel["totals"], sel["subagent_totals"]
        ctx_tbl.add_row("session", Text(fmt(t["output"]), style="bold"),
                        Text(f"output · {fmt(t['input'] + t['cache_write'])} input · {fmt(t['cache_read'])} cache read", style="grey62"))
        ctx_tbl.add_row("subagents", Text(fmt(s["output"]) if sel["subagents"] else "—", style="bold"),
                        Text(f"output across {sel['subagents']} transcripts" if sel["subagents"] else "", style="grey62"))
        ctx_tbl.add_row("trend", "", spark(sel["history"], sel["window"], HISTORY if width >= 130 else 24, pad=False))

        if width >= 120:
            body = Table.grid(expand=True, padding=(0, 3))
            body.add_column(ratio=1)
            body.add_column(ratio=1)
            body.add_row(info, ctx_tbl)
        else:
            body = ctx_tbl
        detail = Panel(body, title=Text.assemble(("▌ ", "orange3"), (sel["name"], "bold")), title_align="left",
                       border_style="grey35", box=box.ROUNDED, padding=(0, 1))
    else:
        detail = Panel(Text("Nothing selected", style="grey50"), border_style="grey35", box=box.ROUNDED)

    keys = Text.assemble(
        (" ↑↓", "bold"), (" select   ", "grey50"), ("s", "bold"), (" sort   ", "grey50"),
        ("c", "bold"), (f" {'hide' if state['show_closed'] else 'show'} closed   ", "grey50"),
        ("q", "bold"), (" quit", "grey50"),
    )

    layout = Layout()
    layout.split_column(
        Layout(header, name="header", size=3),
        Layout(sessions, name="sessions", ratio=1, minimum_size=6),
        Layout(detail, name="detail", size=8),
        Layout(keys, name="keys", size=1),
    )
    return layout, ids


# ───────────────────────────── input & loop ─────────────────────────────


def key_reader(q, stop):
    fd = sys.stdin.fileno()
    while not stop.is_set():
        r, _, _ = select.select([fd], [], [], 0.1)
        if not r:
            continue
        data = os.read(fd, 16).decode(errors="ignore")
        i = 0
        while i < len(data):
            if data.startswith("\x1b[A", i) or data.startswith("\x1bOA", i):
                q.put("up"); i += 3
            elif data.startswith("\x1b[B", i) or data.startswith("\x1bOB", i):
                q.put("down"); i += 3
            else:
                q.put(data[i]); i += 1


def run_tui(args):
    import termios
    import tty

    from rich.console import Console
    from rich.live import Live

    console = Console()
    state = {"sort": 0, "show_closed": True, "selected": None}
    keys, stop = queue.Queue(), threading.Event()
    fd = sys.stdin.fileno()
    old = termios.tcgetattr(fd)
    tty.setcbreak(fd)
    threading.Thread(target=key_reader, args=(keys, stop), daemon=True).start()
    snap, last_poll, tick = None, 0.0, 0
    try:
        with Live(console=console, screen=True, auto_refresh=False) as live:
            while True:
                now = time.monotonic()
                if snap is None or now - last_poll >= args.interval:
                    snap, last_poll = snapshot(args), now
                view, ids = build_view(snap, state, tick, console.size.width)
                live.update(view, refresh=True)
                tick += 1
                try:
                    k = keys.get(timeout=0.12)
                except queue.Empty:
                    continue
                if k in ("q", "Q", "\x03"):
                    break
                if k in ("up", "k", "down", "j") and ids:
                    i = ids.index(state["selected"]) if state["selected"] in ids else 0
                    i = max(0, i - 1) if k in ("up", "k") else min(len(ids) - 1, i + 1)
                    state["selected"] = ids[i]
                elif k == "s":
                    state["sort"] = (state["sort"] + 1) % len(SORTS)
                elif k == "c":
                    state["show_closed"] = not state["show_closed"]
                elif k == "r":
                    last_poll = 0.0
    except KeyboardInterrupt:
        pass
    finally:
        stop.set()
        termios.tcsetattr(fd, termios.TCSADRAIN, old)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--window", type=int, default=200_000, help="context window size in tokens (auto-raised to 1M for [1m] models)")
    ap.add_argument("--recent-hours", type=float, default=24, help="also list closed sessions active within this many hours")
    ap.add_argument("--interval", type=float, default=2.0, help="seconds between file polls")
    ap.add_argument("--once", action="store_true", help="print one JSON snapshot and exit")
    args = ap.parse_args()
    if args.once:
        print(json.dumps(snapshot(args), indent=2))
        return
    try:
        import rich  # noqa: F401
    except ImportError:
        sys.exit("This dashboard needs the 'rich' package: run it as ./dashboard.py (uses uv), or pip install rich.")
    if not sys.stdin.isatty() or not sys.stdout.isatty():
        sys.exit("Run this in an interactive terminal (or use --once for JSON).")
    run_tui(args)


if __name__ == "__main__":
    main()
