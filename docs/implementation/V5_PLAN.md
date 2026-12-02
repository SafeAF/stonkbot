# Stream capture and recovery increment

The December 2 follow-up authorizes continued local development from clean
`main` at `a56b96aee0ed84f4dce4c8b842b4d77c341d6133`. This increment addresses
three concrete remaining paths in roadmap 1C, 5A/5B and 8A. It does not activate
an account, submit an order, accept provider terms or install a timer/service.

1. Add a fixed-origin native IEX minute observation recorder, separately typed
   from historical daily/hourly/five-minute datasets. Retain original raw
   messages, receive-time revisions, debited connection attempts, conservative
   gap evidence and current rights. Freeze finite connection, duration, frame,
   byte and observation allowances; enforce aggregate bounds in PostgreSQL as
   well as the adapter. Provide explicit process lifecycle and strict as-of
   snapshots without implicit historical backdating or trading authority.
2. Add bounded read-only paper recovery over frozen existing client identities
   and an exact fill-history interval. Durable checkpoints follow committed
   financial effects; replay after a crash must conserve cash and reservations.
   Re-lookup terminal order state after fills and reconcile a final account
   snapshot. Recovery never sends, cancels, activates or rearms.
3. Add first-class offline re-normalization of a retained source capture. Bind
   its immutable request, raw object, original time and current normalizer;
   validate current rights separately from the historical capture window.
   Preserve failure proofs and consumed debits. A legacy transport claim is
   explicitly unverified, not newly authenticated by re-normalization.

Migration 27 adds only stream plan/attempt/frame/ending receipts and fixed
capability/limit guards. Migrations 1–26 remain byte-identical. Preserve the
protected authority before applying it, then verify original reservation,
dataset, knowledge, source-request and calibration-debit hashes afterward.

Qualification uses synthetic protocol/chronology/precision fixtures, actual
loopback WebSocket and PostgreSQL tests, direct-role attacks, process
start/stop/reset checks, independent recovery comparisons, the full canonical
suite and an isolated protected backup restore. Actual provider transport,
elapsed forward operation, scientific acceptance and capital approval remain
separate evidence; no external provider call is needed for this increment.
