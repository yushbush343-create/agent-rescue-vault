# QA37 — five-agent local collaboration preview

## Purpose and trust boundary

Five separate agent roles in one project: Leader (orchestrator), Researcher,
Developer, Tester, Reviewer. The existing simulated assignment, dependency,
progress and recovery controls remain authoritative. Chat entries and task
messages are explicitly recorded local data, not provider-generated output or
observed execution. Recording a message does not claim progress, start a
provider, grant a tool permission, or auto-complete a task.

- An individual agent's conversation history is separated by project and
  agent ID; the task channel is shared by simulated agents for that exact
  project task. Separation is logical, not a security boundary against the
  device owner or a party with app-private database access.
- Task-channel messages survive a stopped-task handoff and a database reopen.
  Conversation history is not automatically forwarded during handoff. There
  is no remote delivery or agent inference; any rehearsal is scripted.
- Content is local and bounded: 2,048 UTF-8 bytes per entry, 128 entries per history or task, 512 entries and 256 KiB canonical encoded collaboration data per project. No silent eviction. Use only non-secret text. Never paste provider
  keys, passwords, or sensitive credentials. Known credential-shape checks are
  conservative input safeguards, not a general secret detector.
- Chat and shared-channel bodies are never included in the public task-history
  Markdown export or transmitted to providers merely by recording them.
  Existing recovery checkpoint and handoff snapshots are app-private.
- Native compose uses the existing private multiline text field with exact
  2,048-byte UTF-8 input limit, no autofill/content capture, no personalized IME
  learning request, and no restored draft on lifecycle invalidation. The
  authoritative Rust validation and revision check remain mandatory.
- A stale write fails rather than overwriting a newer project. Saving a message advances the project revision; an older exact recovery or context approval may become historical and require fresh review before handoff. Existing
  QA36 databases without collaboration state remain readable. Use an isolated
  preview package; don't open the same database concurrently with an older APK.

## One-tap scripted rehearsal

In **Projects**, select **Run local rehearsal** when there is capacity for
another project. This explicitly creates a fresh disposable rehearsal workspace;
existing projects are not overwritten. The same core routine is available from
the desktop CLI with a new project ID and explicit confirmation:

    rescue-cli STORE rehearse-collaboration rehearsal-test --confirm-local-demo

The routine creates five local role histories and five dependency-ordered
simulated tasks, deliberately stops the developer's task at a recorded 50%
estimate, writes a recovery checkpoint, transfers it to the reviewer, resumes,
and finishes the exercise. It checks the exact saved project, checkpoint and
handoff receipt after reopening the database. These are scripted exercise
records, not actual AI replies or real software work. If a stage fails, already
committed state in the disposable project remains available for inspection.

## Manual device acceptance (pending physical Tecno)

1. Install the separate QA37 preview beside QA36. Launch, choose a disposable
   new project, and open Agents. Create the five-agent simulated team. Check
   the role labels and reject duplicate creation without adding more agents.
2. Open Leader's Agent chat. Record an operator entry and a manually recorded
   simulated reply. Open Researcher; the Leader entries must not appear.
3. Create a task, open its Shared task channel, and record a message with
   Leader as its simulated author and Update as its kind. Confirm the body
   and attribution; another task must not show that body.
4. Assign and start the task with Developer, report 50% locally, interrupt,
   review a recovery checkpoint, and hand off to Reviewer. Inspect the task
   channel before resuming. The recorded message and progress must persist;
   the Developer's private conversation must not appear in the Reviewer chat.
5. Resume, finish explicitly, close and reopen the app, then inspect task
   history and both distinct chats again.
6. Test rotation, background/return and project switching while a draft is
   open. Verify the draft cannot be silently posted to the wrong scope, and
   does not appear in Android recents/screenshots. Try empty input, a 2,049-byte
   body, harmless Unicode, and a dummy token-shaped value; reject invalid
   entries without corrupting saved history. Test normal and large font,
   TalkBack, keyboard visibility, and Android 13 on Tecno Spark 10 Pro.

## Remaining gates

No live Gemini or GPT connection, provider account authentication, credential
use, billing, execution environment, private network deployment, or physical
phone tests are implied by this milestone. Provider integrations must satisfy
current service eligibility, scoped authorization and rate limits. A later
provider adapter should reuse task messages and separated histories without
exposing one agent's private conversation as another agent's context.
