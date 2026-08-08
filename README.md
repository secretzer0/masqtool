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

Working now:

- `masq-core` — data model, SQLite store, nftables renderer (unit tested).
- `masqtoold` — CLI to init the DB, add rules, render and list nodes.
- `masqd` — renders a node's cached ruleset and applies it via `nft`.

Next layer:

- gRPC + mTLS transport (`proto/masq.proto` is the contract), OTP enrollment
  issuing client certs, the agent watch/reconcile loop, and the ratatui TUI.

## Local pipeline demo (no network yet)

```
cargo build --release
DB=/tmp/masq.db
./target/release/masqtoold init $DB
./target/release/masqtoold add-rule $DB edge1 tcp 10.0.0.0/24 - 0.0.0.0/0 22
./target/release/masqtoold render $DB edge1        # prints the nftables ruleset
sudo ./target/release/masqd apply $DB edge1        # applies it (or --dry-run)
```

## Build

Requires a Rust toolchain. `nft` must be present on edge nodes at apply time.
