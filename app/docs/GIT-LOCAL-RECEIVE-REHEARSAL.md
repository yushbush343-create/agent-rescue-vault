# QA27 offline Git pack and local receive-pack rehearsal

This is a local temporary-repository protocol test boundary, not a real Git
push, credentialed write path, synchronization or checkout. The core module
does not spawn Git, contact services, open databases or modify a real ref.
Only the host integration tests invoke Git on temporary bare fixtures.

## Bounded pack encoding

`git_receive_rehearsal::encode_approved_git_pack` accepts an immutable
`ApprovedGitWriteIntent`, not caller-provided arbitrary object bytes. It
rechecks the non-force/create/delete existing-branch update, generated object
limits, canonical SHA-1 hashes and distinct IDs, one replacement blob, one
commit with exactly one parent (reviewed old tip) and the approved new tree.
The deterministic PACK version 2 format uses ordinary non-delta entries,
exact size headers, zlib streams, object count and trailing SHA-1 checksum.
The output writer reserves room for the trailer and stops at 2 MiB encoded
size, even if the raw generated plan was otherwise valid. The existing
generated object/byte quotas still apply. Unchanged objects referred to by
the replacement trees are not included and must exist at the receiving
fixture repository.

No external Git codec dependency was added; the existing locked flate2 Rust
backend and Gitoxide hash implementation are reused.

## Explicit local rehearsal

`prepare_local_receive_pack_rehearsal` consumes the approved intent, checks
the same repository/branch labels and old-tip observation, and parses a
bounded genuine local receive-pack v0 reference advertisement. It requires
one exact existing reviewed branch at the old OID, explicit SHA-1 and
report-status capabilities, no duplicate/malformed refs or unknown framing.
No branch creation, deletion, alternate ref, force, redirect or retry.

The resulting immutable bytes contain one old/new/ref command pkt-line with
only report-status capability, one flush, then the encoded pack. This is
not a production send interface. The type contains no credentials, URL,
transport, path to a local repository, executable, Debug or Serialize
implementation. A separately authorized future credentialed write transport
would have to establish remote source identity, branch protections,
permissions, and fresh compare-and-swap lease. Local fixture labels alone
do not confer remote authorization.

`verify_local_receive_pack_report` accepts only a bounded report-status v1
shape: unpack line, one exact reviewed ref status, flush/no trailing bytes.
It returns a *reported* accepted/rejected status, never raw error text or
proof that a live server changed its ref. A test independently reads the
actual local ref to confirm its state.

## Genuine local fixture evidence

`cargo test --locked -p rescue-core --test git_receive_rehearsal` creates
scratch Git SHA-1 working/bare repositories and uses a local fixture fetch
(no remote hosts). The bare fixture has receive.denyNonFastForwards=true and
receive.denyDeletes=true. Git 2.56.1 accepts the encoded one-note update using
local `git receive-pack --stateless-rpc`; tests check the new bare ref,
precise note bytes, untouched other note, one-path tree diff, and unchanged
working repository HEAD. Another case advances the bare branch to an
independent sibling after advertisement, proving the stale old-to-new
command is rejected and sibling ref remains unchanged. Stale advertisements,
missing/duplicate refs, wrong capability/ref/report framing and excess bytes
are rejected. The writer unit test checks trailer reservation and varints.

These checks establish local protocol interoperability and stale update
rejection only. No actual authenticated write, remote push, branch update
outside the temporary fixture or production authorization flow is verified.
