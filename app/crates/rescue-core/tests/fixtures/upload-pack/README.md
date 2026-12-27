# Offline Git smart-upload-pack fixture
These files contain a locally authored note and one commit prepared using Git
2.56.1. No real vault or remote content is present.

Regeneration (in an empty scratch directory, no remote):
```sh
git init -q --object-format=sha1 --initial-branch=main
printf 'fixture note\n' >Note.md
git add Note.md
GIT_AUTHOR_DATE=2020-01-01T00:00:00Z GIT_COMMITTER_DATE=2020-01-01T00:00:00Z \
  git -c user.name=Fixture -c user.email=fixture@example.invalid \
  -c commit.gpgsign=false commit -qm fixture
oid=$(git rev-parse HEAD)
printf '%s\n' "$oid" >oid.txt
(printf '001e# service=git-upload-pack\n0000'; git upload-pack --stateless-rpc --advertise-refs .) >advertisement.bin
printf '0032want %s\n00000009done\n' "$oid" >request.bin
git upload-pack --stateless-rpc . <request.bin >response.bin
```

The response is a pkt-line NAK followed by an unframed pack of three Git
objects. The existing Gitoxide gix-hash dependency validates the pack checksum;
no new dependency or embedded copy of Git source is used. A matching checksum
does not validate the fork/parent relationships, decompression bounds, resolved
deltas, individual object IDs, the wanted tip, or paths.

## Delta fixture
`delta-response.bin` is a second whole-history Git 2.56.1 upload-pack response:
two commits, two trees, an empty blob, a normal blob and one ref-delta blob.
`git index-pack --strict` and `git verify-pack -v` accepted the extracted pack
with one delta chain of length one. Wave 3 also checks an OFS-delta response
from the same repository, `ofs-delta-response.bin`, with Git-requested
`ofs-delta` capability instead of the default ref-delta. Both decoded outputs
must match the known Git object IDs and the two actual note versions.

Regenerate in a different empty scratch repository:
```sh
git init -q --object-format=sha1 --initial-branch=main
python3 -c 'print("".join(f"Test line {i:04d} shared material and content for fixture object\n" for i in range(700)),end="")' >Note.md
git add Note.md
GIT_AUTHOR_DATE=2020-01-01T00:00:00Z GIT_COMMITTER_DATE=2020-01-01T00:00:00Z \
  git -c user.name=Fixture -c user.email=fixture@example.invalid \
  -c commit.gpgsign=false commit -qm initial
sed -i 's/Test line 0345/Changed line 0345/' Note.md
touch Empty.md
git add Note.md Empty.md
GIT_AUTHOR_DATE=2020-01-01T00:01:00Z GIT_COMMITTER_DATE=2020-01-01T00:01:00Z \
  git -c user.name=Fixture -c user.email=fixture@example.invalid \
  -c commit.gpgsign=false commit -qm update
oid=$(git rev-parse HEAD)
printf '%s\n' "$oid" >delta-oid.txt
printf '0032want %s\n00000009done\n' "$oid" | git upload-pack --stateless-rpc . >delta-response.bin
printf '003cwant %s ofs-delta\n00000009done\n' "$oid" | git upload-pack --stateless-rpc . >ofs-delta-response.bin
```

## Decoder provenance and constraints
Wave 2 uses the pinned [flate2 1.1.11](https://github.com/rust-lang/flate2-rs)
(MIT OR Apache-2.0), selecting its Rust backend `miniz_oxide` rather than linking
an Android platform zlib. Existing Gitoxide gix-hash computes SHA1 object IDs.
This uses library APIs, not transplanted Git code. The decoder validates exact
non-delta compression boundaries, declared sizes and object count with bounded
allocations, and requires the computed wanted object ID to identify a commit.
Wave 3 adds in-pack REF/OFS-delta resolution with explicit 16-link depth and
32 MiB work limits, checked variable-length integers, source and result bounds,
and independently capped 8 MiB reconstructed output. Missing/cyclic/thin bases,
duplicate IDs, malformed commands and mismatched lengths fail closed.
It does not parse commit/tree/tag payload semantics, validate reachable graph
closure, authorize content, or perform filesystem extraction/checkout.

## Depth-one fixtures (Wave 4)
The shallow fixtures were generated with Git 2.56.1. Unlike whole-history
negotiation, depth one sends the explicit capability and `deepen 1`. Actual
Git emits a `0034shallow <40-hex-id>` pkt-line without a newline, then a flush,
NAK and raw PACK. The parser also permits the exact optional LF pkt-line,
but rejects missing/extra/unshallow/mismatched markers or flushes.

In a new empty scratch repository:
```sh
git init -q --object-format=sha1 --initial-branch=main
printf 'fixture prior note\n' >Note.md
git add Note.md
GIT_AUTHOR_DATE=2020-01-01T00:00:00Z GIT_COMMITTER_DATE=2020-01-01T00:00:00Z \
  git -c user.name=Fixture -c user.email=fixture@example.invalid \
  -c commit.gpgsign=false commit -qm initial
printf 'fixture current note\n' >Note.md
git add Note.md
GIT_AUTHOR_DATE=2020-01-01T00:01:00Z GIT_COMMITTER_DATE=2020-01-01T00:01:00Z \
  git -c user.name=Fixture -c user.email=fixture@example.invalid \
  -c commit.gpgsign=false commit -qm update
oid=$(git rev-parse HEAD)
printf '%s\n' "$oid" >shallow-oid.txt
(printf '001e# service=git-upload-pack\n0000'; git upload-pack --stateless-rpc --advertise-refs .) >shallow-advertisement.bin
printf '003awant %s shallow\n000ddeepen 1\n00000009done\n' "$oid" >shallow-request.bin
git upload-pack --stateless-rpc . <shallow-request.bin >shallow-response.bin
```
The shallow pack has three objects and the selected commit still contains its
original parent ID, but the parent object is absent. The separate
`shallow-root-response.bin` reuses the original single-commit `oid.txt` fixture,
sending the same depth-one negotiation; Git still sends a shallow marker for
the root commit. These are offline fixture checks, not a claim of GitHub
connectivity or authenticated synchronization. The HTTPS function requests
only the reviewed shallow tip when a fresh advertisement supports it and
does not fall back to whole history, checkout or write to the remote.

## Comparison fixtures (Wave 6)
These two Git-generated shallow snapshots are local test evidence only.
They include exact unchanged/modified/deleted/added Markdown paths, a regular
note transitioning to invalid UTF-8, a previously ineligible file becoming
valid, a note path becoming a directory, and a hidden note which is never
eligible. The selected before/after root trees are compared by exact path and
canonical blob ID only. Skipped IDs/bodies are not reported and no deletion
is applied.

Regenerate in a fresh scratch repository:
```sh
git init -q --object-format=sha1 --initial-branch=main
printf 'unchanged note\n' >Unchanged.md
printf 'modified previous\n' >Modified.md
printf 'deleted previous\n' >Deleted.md
printf 'previously eligible\n' >Ineligible.md
printf '\377' >Eligible.md
printf 'folder prior note\n' >Folder.md
mkdir .obsidian
printf 'hidden note\n' >.obsidian/Hidden.md
git add .
GIT_AUTHOR_DATE=2020-01-01T00:00:00Z GIT_COMMITTER_DATE=2020-01-01T00:00:00Z \
  git -c user.name=Fixture -c user.email=fixture@example.invalid \
  -c commit.gpgsign=false commit -qm before
# Write fixture output outside the repository being staged.
emit() {
  oid=$(git rev-parse HEAD)
  printf '%s\n' "$oid" >"$OUT/compare-$1-oid.txt"
  (printf '001e# service=git-upload-pack\n0000'; git upload-pack --stateless-rpc --advertise-refs .) >"$OUT/compare-$1-ad.bin"
  printf '003awant %s shallow\n000ddeepen 1\n00000009done\n' "$oid" | git upload-pack --stateless-rpc . >"$OUT/compare-$1-response.bin"
}
# Set OUT to an existing scratch output directory first.
emit before
rm Deleted.md Folder.md
mkdir Folder.md
printf 'directory non-note\n' >Folder.md/other.txt
printf 'modified current\n' >Modified.md
printf 'added current\n' >Added.md
printf '\377' >Ineligible.md
printf 'now eligible\n' >Eligible.md
git add -A
GIT_AUTHOR_DATE=2020-01-01T00:01:00Z GIT_COMMITTER_DATE=2020-01-01T00:01:00Z \
  git -c user.name=Fixture -c user.email=fixture@example.invalid \
  -c commit.gpgsign=false commit -qm after
emit after
```
Both extracted packs pass Git index-pack and verify-pack (10 and 11 objects,
no parent history included). A separate host bound test uses Git mktree and
commit-tree with the maximum 4,096 entries per snapshot to test the exact
8,192-path comparison union and rejection of 4,097 tree entries.

## Authenticated selected-note regression fixtures (QA27 Wave 7)

These are local synthetic SHA-1 repositories, used only with the private fake
HTTP transport. The matrix has two paths referencing the same valid blob,
plus five ineligible Markdown bodies (invalid UTF-8, NUL control, blank,
hidden label and 65,537-byte body). The second commit adds `note.md`, colliding
with `Note.md` under case folding. The entire selected tree must fail for the
second commit; no partial list or selected content may escape.

Regenerate in an empty scratch repo (no remote), using Git and Python:
```sh
git init -q --object-format=sha1 --initial-branch=main
git config user.name Fixture
git config user.email fixture@example.invalid
git config commit.gpgsign false
mkdir Docs
printf 'shared valid body\n' >Note.md
cp Note.md Docs/Alias.md
printf '\377\376\000' >BadUtf8.md
printf '\000control\n' >Control.md
printf '\n \t' >Blank.md
printf 'hidden\n' >.Hidden.md
python3 -c 'open("Large.md","wb").write(b"x"*65537)'
git add --all
GIT_AUTHOR_DATE=2020-01-01T00:00:00Z GIT_COMMITTER_DATE=2020-01-01T00:00:00Z git commit -qm fixture
capture() {
  oid=$(git rev-parse HEAD)
  printf '%s\n' "$oid" >"$1-oid.txt"
  (printf '001e# service=git-upload-pack\n0000'; git upload-pack --stateless-rpc --advertise-refs .) >"$1-ad.bin"
  printf '003awant %s shallow\n000ddeepen 1\n00000009done\n' "$oid" | git upload-pack --stateless-rpc . >"$1-response.bin"
}
capture /absolute/output/directory/auth-note-matrix
printf 'other\n' >note.md
git add note.md
GIT_AUTHOR_DATE=2020-01-01T00:01:00Z GIT_COMMITTER_DATE=2020-01-01T00:01:00Z git commit -qm collision
capture /absolute/output/directory/auth-note-collision
```

Write captures outside the scratch repository so the fixture commit does not
accidentally include generated files. Actual pack compression and capability
agent labels can differ across Git versions, but canonical object IDs remain
the same. No token/account/remote request was used.

## Authenticated note Basic-echo fixture (QA29)

This synthetic fixture deliberately contains the exact Basic base64 credential
payload for the **fake** test-only account used by the private HTTP test
adapter. No real username, token, endpoint call or vault body is present.
The payload appears only after decompression of a valid selected Git blob;
the transport must reject it rather than issue an approved private-copy
artifact. Regenerate in an empty scratch Git repository:
```sh
git init -q --object-format=sha1 --initial-branch=main
git config user.name Fixture
git config user.email fixture@example.invalid
git config commit.gpgsign false
python3 -c 'import base64; open("Note.md", "wb").write(b"fixture echo: Basic "+base64.b64encode(b"fixture-user:fixture-only-not-a-real-token")+b"\n")'
git add Note.md
GIT_AUTHOR_DATE=2020-01-01T00:00:00Z GIT_COMMITTER_DATE=2020-01-01T00:00:00Z git commit -qm 'synthetic header echo'
# Set fixture to the absolute output directory outside this scratch repo.
oid=$(git rev-parse HEAD)
printf '%s\n' "$oid" >"$fixture/auth-note-basic-echo-oid.txt"
git rev-parse HEAD:Note.md >"$fixture/auth-note-basic-echo-blob.txt"
(printf '001e# service=git-upload-pack\n0000'; git upload-pack --stateless-rpc --advertise-refs .) >"$fixture/auth-note-basic-echo-ad.bin"
printf '003awant %s shallow\n000ddeepen 1\n00000009done\n' "$oid" | git upload-pack --stateless-rpc . >"$fixture/auth-note-basic-echo-response.bin"
```

## Public snapshot path eligibility fixture (QA29 Wave 3)

An entirely synthetic local Git repo has one valid shared blob at five
different paths. Two are ordinary Markdown candidates, three are ineligible:
hidden and known GitHub credential-shaped basename/directory. The latter
labels are examples only, not real secrets. Regenerate in an empty scratch
Git directory with output captures outside it:
```sh
git init -q --object-format=sha1 --initial-branch=main
git config user.name Fixture
git config user.email fixture@example.invalid
git config commit.gpgsign false
mkdir Docs GITHUB_PAT_fixture_only
printf 'same synthetic note\n' >Note.md
cp Note.md Docs/Alias.md
cp Note.md .Hidden.md
cp Note.md ghp_fixture_only.md
cp Note.md GITHUB_PAT_fixture_only/Note.md
git add --all
GIT_AUTHOR_DATE=2020-01-01T00:00:00Z GIT_COMMITTER_DATE=2020-01-01T00:00:00Z git commit -qm 'synthetic path labels'
# Set fixture to the absolute output directory outside this scratch repo.
oid=$(git rev-parse HEAD)
printf '%s\n' "$oid" >"$fixture/public-path-eligibility-oid.txt"
(printf '001e# service=git-upload-pack\n0000'; git upload-pack --stateless-rpc --advertise-refs .) >"$fixture/public-path-eligibility-ad.bin"
printf '003awant %s shallow\n000ddeepen 1\n00000009done\n' "$oid" | git upload-pack --stateless-rpc . >"$fixture/public-path-eligibility-response.bin"
```
