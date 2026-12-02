@AGENTS.md

# Claude Code Notes

`AGENTS.md` (imported above) is the single source of truth for every agent toolchain; edit the
rules there, never here. Project skills live in `.agents/skills/` and are exposed to Claude Code
through the `.claude/skills` symbolic link.

Before building or testing, follow **Fast Build and Test Loop (MANDATORY)** in `AGENTS.md`:
per-crate commands while iterating, the full workspace gate once before the commit, one heavy
build at a time, and long builds in the background without a short `timeout`.
