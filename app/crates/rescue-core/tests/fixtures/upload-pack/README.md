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
