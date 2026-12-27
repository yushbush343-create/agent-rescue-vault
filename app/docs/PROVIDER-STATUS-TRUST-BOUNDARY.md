# Provider status trust boundary — Phase 5 foundation

Provider catalog metadata, a successful connection check, advertised models,
and registration are not agent execution evidence or dispatch permission.
The existing execution registry accepts only local simulation status updates.
The provider status accessor reports effective Disconnected until a genuinely
authorized execution connector is implemented. No assignment or handoff
recipient can be a provider merely on the basis of catalog metadata or a
caller-asserted observation.

Formerly persisted provider observations and assignments remain readable and
serializable unchanged. They are historical local records, not proof of live
connection, active work, or stopped remote execution. Dashboard historical
counts remain separate from simulated status counts. Reopening or recovering
an interrupted local task does not delete ownership or rewrite its historical
provider record.

A legacy provider-owned task is not automatically released or handed off:
there is no independent stopped-execution proof. This is an unresolved manual
recovery gate, not a claim that the provider is currently running. Future
connector work must obtain the appropriate scoped stopped evidence before
changing ownership. Simulated agents keep their existing explicit local
assignment, interruption, resume, release, and handoff workflows.

No catalog probe consumes provider execution authority, runs a model or task,
switches accounts, bypasses rate limits, or verifies live completion.
