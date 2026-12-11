# Reference prototype

`dashboard.py` is the Python + rich prototype cctop grew from. It was run
against real Claude Code 2.1.34x sessions and its numbers were checked by hand.

Use it to confirm parsing behavior (deduping by `message.id`, context from the
latest main-chain call, compaction handling, subagent totals). Do not port its
structure; follow `AGENTS.md` and `docs/PLAN.md`. Delete this folder once cctop
reaches phase 3.

Run it with `python3 dashboard.py` (needs `rich`) or `--once` for JSON.
