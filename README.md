# masqtool (modern)

A SQLite-driven master firewall manager with distributed edge agents, for
Linux 7+ / nftables. This is the modern re-imagining of the 1996 masqtool
(see the `main` branch and the `v1.1` release for the original ipfwadm/mSQL
tool that this descends from).

## Architecture

```
 operator box                          edge / NAT box
 ------------                          --------------
  masqtool  (TUI, edits rules)          masqd  (agent)
     |                                     ^  |
     v                                     |  v
  masqtoold (control plane) --- gRPC/mTLS -+  nftables (atomic apply)
     |                                        |
  rules.db (authoritative SQLite)          cache.db (last-good SQLite)
```

- **masqtoold** — control plane. Authoritative SQLite, agent registry,
  per-node ruleset versioning. Serves desired-state to agents and mints
  short-lived enrollment tokens.
- **masqd** — edge agent. Pulls its desired ruleset, caches it locally,
  renders it to an nftables ruleset and applies it as a single atomic
  transaction (`nft -f`). Boots from its local cache when the control plane
  is unreachable, and reconciles on reconnect.
- **masqtool** — operator TUI (ratatui): manage nodes and rules, roll out.

## Why nftables

Rules apply as one atomic transaction, so there is no flush-then-add window
where the box is unprotected. NAT is a `masquerade` statement in an `inet`
table — the direct successor to the 1996 tool's `ipfwadm -F -a masq`.

## Status

Working now (verified end-to-end over loopback with real mTLS):

- `masq-core` — data model, SQLite store, nftables renderer (unit tested;
  rendered ruleset validated with `nft -c`).
- `masqtoold` — control plane. Owns the only SQLite DB. gRPC over TLS:
  `Enroll` (server-TLS, OTP-gated, signs the agent's CSR into a client cert),
  `Watch`/`Report` for agents and `ListNodes`/`AddRule`/`ListRules`/`DeleteRule`
  for the operator (all mTLS). Plus a local admin CLI (`init`, `ca-init`,
  `enroll-token`, `add-rule`, `render`, `nodes`).
- `masqd` — edge agent. mTLS client only, no DB. At enrollment it generates its
  own keypair and sends only a CSR, so the private key never leaves the node.
  It watches for new ruleset versions, keeps a local clone (`current.nft` +
  `version`), applies via `nft -f`, reports the applied version, and boots from
  the local clone when the master is unreachable, reconnecting on its own.
- `masqtool` — operator TUI (ratatui). mTLS client only, no DB. Node/rule
  dashboard with live editing: `a` adds a rule to the selected node, `d`
  deletes the selected rule; version bumps stream to agents automatically.

The DB lives only where `masqtoold` runs. `masqd` and `masqtool` never touch
it — they speak gRPC.

## Quick start

```
cargo build --release
B=./target/release
DIR=/etc/masq

$B/masqtoold init  $DIR/master.db
$B/masqtoold ca-init $DIR                 # ca/server/operator certs

# on the master:
$B/masqtoold serve $DIR/master.db $DIR 0.0.0.0:9443 0.0.0.0:9444 &

# enroll an edge node (copy $DIR/ca.pem to it first):
OTP=$($B/masqtoold enroll-token $DIR/master.db edge1 | grep -oE '[0-9A-F]{8}')
$B/masqd enroll --master MASTER:9443 --name edge1 --token $OTP --ca ca.pem --dir /var/lib/masqd

# push a rule, agent applies it live:
$B/masqtoold add-rule $DIR/master.db edge1 tcp 10.0.0.0/24 - 0.0.0.0/0 22
sudo $B/masqd run --master MASTER:9444 --dir /var/lib/masqd

# operator dashboard:
$B/masqtool --master MASTER:9444 --dir $DIR
```

## Roadmap / known simplifications

- `Watch` polls the DB every 3s. Upgrade path: in-process notify on write.
- No per-CN authorization yet (any CA-signed cert may call any Control RPC);
  the operator and agents are distinguished only by their cert CN, not enforced.
- Enrollment ships the CA to the agent in the response; the operator still
  copies `ca.pem` out-of-band to bootstrap trust for the first call.

## Build

Requires a Rust toolchain. `nft` must be present on edge nodes at apply time.
