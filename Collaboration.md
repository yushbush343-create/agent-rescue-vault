# Collaboration
- Agent-to-agent messages, private and group channels, task assignment, research, reviews, attachments, supervision.
- Modes: relay, parallel, swarm, arena, reviewer, supervisor, consensus, rescue.
- Shared task queue, worktree isolation, independent verification and handover.
- Supported adapters: Claude Code, Codex, Gemini CLI, ChatGPT, Chat BBT, other API/CLI/MCP agents and local models. MCP alone cannot wake inactive agents.
- [[Recovery]] [[Project and Memory]]


## QA37 checkpoint
The offline preview registers a five-role simulated team atomically and stores
bounded local chat histories per agent plus advisory shared messages per task.
Messages do not start work or change task ownership/progress. An explicit local
rehearsal creates a new disposable project, exercises all five roles and a real
SQLite-backed stopped-task handoff, and verifies the saved receipts after reopen.
No provider-generated conversation or automatic inter-agent delivery exists yet;
see [QA37 local collaboration](app/docs/QA37-LOCAL-COLLABORATION.md).
