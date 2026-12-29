# Agent Rescue development plan

Agent Rescue is an Android command center for coordinating AI agents and recovering interrupted work. The goal is to let you plan, supervise, rescue and review a project from your phone.

[Roadmap](Roadmap.md) · [Project status](Project%20Status.md) · [Master development prompt](Master%20Development%20Prompt.md)

## 1. Development roadmap

**Planning baseline — local QA39 preview.** Android 13 emulator tests covered simulated recovery, reopening the project and reviewing redacted Markdown. They stopped before saving the file. The QA39 app changes are separate from this plan. Live execution, external synchronization and physical phone acceptance remain open.

| Phase | Area | Progress |
|---|---|---|
| 1 | Rust foundation and Android app | Local preview working |
| 2 | Projects and task management | Local workflow working |
| 3 | Checkpoints and recovery | Simulated handoff verified |
| 4 | Obsidian and GitHub synchronization | Partial |
| 5 | Real AI agent connectivity | Partial, live authorization pending |
| 6 | Multi-agent collaboration | Local simulation and historical result review |
| 7 | MCP server and client | Planned |
| 8 | Terminal, SSH and cloud computers | Planned |
| 9 | Agent vision and self-inspection | Planned |
| 10 | Security, optimization and production | Ongoing |

## 2. Main app workflow

The diagrams show the intended product. You approve the plan before work starts and review the exact changes before publication.

```mermaid
flowchart TD
    A[Open Agent Rescue] --> B[Dashboard]
    B --> C[Create or open a project]
    C --> D[Select the GitHub repository and Obsidian vault]
    D --> E[Connect authorized agents]
    E --> F[Describe the goal]
    F --> G[Leader proposes a plan]
    G --> H{Approve the plan?}
    H -->|Revise| G
    H -->|Yes| I[Assign tasks and dependencies]
    I --> J[Run independent tasks in parallel]
    J --> K[Monitor progress and save checkpoints]
    K --> L{Interrupted?}
    L -->|Yes| M[Open rescue workflow]
    M --> N[Restore context and confirm ownership]
    N --> J
    L -->|No| P[Test and review]
    P --> Q{Passed?}
    Q -->|No| I
    Q -->|Yes| R[Review changes and export contents]
    R --> S{Approve commit and sync?}
    S -->|Revise| I
    S -->|Yes| T[Commit and verify synchronization]
    T --> U{Sync verified?}
    U -->|No| V[Inspect conflicts or failures]
    V --> R
    U -->|Yes| W[Update project memory and finish]
```

## 3. Multi-agent collaboration

```mermaid
flowchart TD
    U[You] <--> A[Agent Rescue]
    A <--> L[Leader]
    L <--> R[Researcher]
    L <--> D[Developer]
    L <--> T[Tester]
    L <--> V[Reviewer]
    R <--> M[(Shared project memory)]
    D <--> M
    T <--> M
    V <--> M
    M <--> S[Reviewed synchronization]
    S <--> O[Obsidian]
    S <--> G[GitHub]
```

These assignments are examples. Each connection needs its own authorization. A label on an imported comment cannot establish agent identity or availability.

| Role | Example agent | Responsibility |
|---|---|---|
| Leader | ChatGPT | Propose a plan, coordinate dependencies and report progress |
| Researcher | Chat BBT | Investigate options and collect evidence |
| Developer | Codex | Implement changes and record decisions |
| Tester | Gemini CLI | Run tests and reproduce failures |
| Reviewer | Claude Code | Independently assess changes and remaining risks |

## 4. Rescue workflow

A lost connection can leave a worker running. Confirm that work has stopped before transferring ownership to prevent duplicate execution.

```mermaid
flowchart TD
    A[Agent working] --> B[Save checkpoint]
    B --> C{Interrupted?}
    C -->|No| A
    C -->|Yes| D[Investigate the interruption]
    D --> E{Execution confirmed stopped?}
    E -->|Unknown| F[Pause and verify with the operator]
    F --> E
    E -->|Yes| G[Generate recovery package]
    G --> H[Select the same or a replacement agent]
    H --> I[Review context and approve transfer]
    I --> J[Restore the checkpoint]
    J --> K[Verify previous work and record ownership]
    K --> A
```

The recovery package should include the original instructions, approved plan, completed and remaining work, changed files, errors, attempted fixes, test results, relevant project memory, latest checkpoint and recommended next action. Review the package for sensitive information before sharing it.

## 5. Proposed mobile interface

The dashboard puts interrupted work first. All numbers and agent states below are illustrative.

```text
┌─────────────────────────────────────┐
│ Agent Rescue               Settings │
│ Project     Agent Rescue          ▼ │
│                                     │
│ Overall progress                    │
│ ████████████░░░░░░░░  60%           │
│ 5 agents · 12 tasks · 3 working     │
│                                     │
│ Rescue required                     │
│ Developer interrupted at 50%        │
│ [ Review checkpoint ]  [ Rescue ]   │
│                                     │
│ Leader        Coordinating          │
│ Researcher    Researching           │
│ Developer     Interrupted           │
│ Tester        Waiting               │
│ Reviewer      Reviewing             │
│                                     │
│ [ + New task ]       [ Team chat ]  │
│ Home   Tasks   Agents   Memory   ⋯  │
└─────────────────────────────────────┘
```

## 6. Proposed development milestones

| Milestone | Deliverable | Acceptance check |
|---|---|---|
| QA40 | Android Markdown export | Save through the system picker into a disposable vault, compare the file with the reviewed bytes and verify cancellation. |
| QA41 | Dashboard, navigation and recovery | Find interrupted work, inspect the checkpoint and return to the task on narrow and wide screens. |
| QA42 | Authorized ChatGPT and Chat BBT bridge | Check live reads against independently confirmed accounts and show failures without implying availability. |
| QA43 | Task delivery and result collection | Trace one authorized task to its response and prevent duplicate delivery. |
| QA44 | Shared conversations and project memory | Share only approved context and verify project isolation. |
| QA45 | Interruption detection and replacement | Confirm the original worker stopped, transfer ownership once and resume from a reviewed checkpoint. |
| QA46 | Reviewed GitHub and Obsidian sync | Preview the exact changes, handle conflicts and verify the approved write at its destination. |
| QA47 | Tecno Spark 10 Pro acceptance | Exercise the complete workflow on Android 13, including touch, keyboard, rotation, TalkBack and reopening. |
| QA48+ | MCP, computing environments and autonomous coordination | Introduce capabilities incrementally with scoped permissions and operator controls. |

## 7. First complete MVP

- [ ] Open Agent Rescue on an Android phone.
- [ ] Connect a project and authorized agents.
- [ ] Describe what to build.
- [ ] Review and approve the proposed development plan.
- [ ] Monitor collaboration and progress.
- [ ] Recover interrupted work with another agent.
- [ ] Review completed work and test evidence.
- [ ] Approve and verify synchronization with GitHub and Obsidian.

**Next proposed step** — QA40. Development is paused pending your command.
