# Acquired corporate-action evidence

The acquired price stream remains unadjusted and retains its original dataset
identity. `actions::prepare` builds a separate proposal from a completed Alpaca
acquisition. It checks the immutable database request, output object, provenance,
calendar, every accepted raw page, and the registered dataset against the local
content addressed objects. The price data are never rewritten to label an empty
response as action free.

The proposal binds the exact dataset, acquisition, output, normalized input,
calendar, provenance, action page ordinals, raw hashes, receipt times, symbols and
replay interval. Its content digest changes if any of those facts, normalized
events, blockers, or limitations change. Proposals are unreviewed evidence and
carry no qualification or trading authority.

## Supported captured events

The normalizer supports forward and reverse splits without a ticker change, and
ordinary domestic USD cash dividends without due bills. It uses `ex_date` at the
declared regular session open for split and dividend entitlement. It preserves
the actual source `payable_date` and makes dividend cash available at the next
America/New_York midnight after that date, using timezone rules rather than a
fixed 24 hour addition. This is an explicit conservative modeling convention;
the source supplies dates rather than an observed brokerage cash credit time.
It cannot fund trades during the stated pay date. Gross contractual dividend
accounting does not model withholding or delayed brokerage credits.

Rates are parsed from their original JSON numeric lexemes. The implementation
does not convert the source rate to a floating point number and round it to
micro-dollars. More than six significant fractional decimal digits and exponent
notation block the event. Trailing fractional zeros are harmless. Split ratios
are reduced exactly to integer numerator and denominator. Fractional positions
or lot quantities that the exact replay ledger cannot represent block replay;
cash in lieu is unsupported.

Identical records repeated across pages are deduplicated by source ID, action
type and exact record content. Conflicting IDs, a different requested symbol, a missing
effective session, unsupported populated action groups, foreign or special
dividends, non-USD currency, ticker changes, changed or partially supplied
CUSIP/ISIN identity pairs, and due bills produce blockers.
An attestation cannot override these blockers. Supported records with effective
dates outside the exact dataset interval are retained in the proposal's
`outside_scope` list rather than applied to the replay.

The core action replay checks chronology again. It applies entitlements before
ex-session trading, pays receivables when their source pay date is reached,
preserves exact ledger invariants, and clears pre-split indicator history and
pending decisions before warming up again. This avoids fabricating adjusted
historical indicators from an unadjusted stream.

## What review means

Alpaca's endpoint filters and sorts on `process_date`. The provider also describes
possible processing delays. A query over the price interval, even when every
page is archived successfully, cannot prove that it contains every action with
an effective date in that interval. Empty responses supply no such proof.
See [Alpaca corporate actions](https://docs.alpaca.markets/us/reference/corporateactions-1)
and [the documented start/end date semantics](https://docs.alpaca.markets/us/v1.1/reference/corporateactions-1).

`ReviewAttestation` must bind the proposal digest, exact symbols and interval,
review time after the archived receipts, reviewer, review reference, process-date
coverage reference, security identity reference, and currency evidence. It must
acknowledge corrected history and say that the captured records were reviewed.
There are two distinct claims:

* `captured_provider_records_only` explicitly sets both complete action coverage
  and absence of unsupported actions to false. The operator must accept the
  knowledge limitations. Replay may apply the supported captured records and
  prominently reports unknown complete corporate-action coverage and unknown
  historical identity continuity. Its results remain exploratory and unqualified.
* `operator_attested_complete` requires affirmative effective-interval coverage
  and absence-of-unsupported-actions attestations. The operator must actually
  have evidence for both, beyond the process-date endpoint snapshot.

Neither claim is independent statistical validation, historical publication
evidence, permission to redistribute data, or permission to trade. Both keep
`qualified: false` and `live_eligible: false`. A real acquisition does not make a
model, strategy, backtest, or profitability claim qualified.

## Durable review boundary

Migration 0012 adds append-only `quant.action_evidence`. Its review function
requires the actual PostgreSQL `session_user` to be
`kerrco_validation_operator`; a JSON reviewer name or `SET ROLE` does not satisfy
that check. The function verifies the completed acquisition and exact immutable
action page receipts, records the coverage basis and authenticated reviewer, and
appends an audit event. Research receives read access and cannot insert reviews.

The protected operator mounts the public research state read only. Review
recomputes the proposal from the retained objects before inserting its database
record; it writes no files into the research store. Research resolves an approved
evidence ID, checks its content identity and reconstructed stream, and freezes
that evidence ID, stream ID and coverage basis in an experiment before replay.

Operator review of provider records is distinct from protected independent
validation. Captured-only review does not approve a statistical claim, complete
corporate-action coverage, data rights, an instrument identity history, or a live
portfolio. Synthetic tests exercise the mechanics without providing independent
review of any real market history.

## Operator workflow

Prepare a proposal from an already completed acquisition and its exact dataset:

```bash
scripts/kerrco-protected research action-prepare --acquisition ACQUISITION_ID --dataset DATASET_ID
```

The command prints a domain-separated `proposal_id`, the canonical object's
`proposal_hash`, event counts and blockers. The trusted host operator can copy
that exact object from `.runtime/protected/public/state/objects/PROPOSAL_HASH`
into `.runtime/protected/private/inbox/action-proposal.json` with owner-only
permissions. Inspect the proposal locally; do not paste licensed records or
credentials into an agent conversation. A proposal with blockers cannot be
reviewed into an executable stream.

Create an owner-private `action-review.json` in the same private inbox using the
strict `ReviewAttestation` contract in
[the adapter](../../crates/quant-adapters/src/actions.rs). Bind the exact
proposal ID, symbols, interval and current review time. State the real reviewer
and references for process-date coverage, identity continuity and currency.
For captured-only review use `coverage_basis=captured_provider_records_only`,
both completeness flags false, and acknowledge the corrected-history and
knowledge limitations. A software check must identify itself as such; it cannot
substitute a human identity or assert independent methodological approval.

```bash
scripts/kerrco-protected operator action-review --proposal /inbox/action-proposal.json --review /inbox/action-review.json
# Use the returned action_evidence identity:
scripts/kerrco-protected research replay --dataset DATASET_ID --strategy /inbox/strategy.json --actions EVIDENCE_ID
scripts/kerrco-protected research research --dataset DATASET_ID --windows 5,10,20 --max-trials 3 --actions EVIDENCE_ID
scripts/kerrco-protected research worker --max-jobs 3
```

The strategy file belongs in the **public** inbox; private review inputs remain
in the operator inbox. `queue` also accepts `--actions EVIDENCE_ID`. Every
experiment freezes the evidence, normalized stream, dataset, strategy, execution,
executable and lockfile identities before execution. The queued redundant stream
digest must agree. Attempts, accepted result hashes and complete action reports
remain bound to the ordinary job fence and atomic acceptance transaction.
`diagnose`, `walk-forward` and protected confirmation do not accept this
captured-only action path; their existing action-free requirements remain.
