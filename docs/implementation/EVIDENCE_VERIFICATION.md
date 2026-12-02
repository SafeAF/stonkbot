# Evidence and protected preservation verification

This records focused evidence for the expansion software. The all-phases canonical verification record remains authoritative for the final full suite. No result below establishes strategy quality, genuine independent scientific acceptance, or live authority.

## Focused checks

- Core evidence tests passed: exact Clopper-Pearson references, deterministic complete-program execution, seed overlap and compute-budget rejection, rights expiry/AI-use denial, strict availability equality and revision lineage, prospective stop/restart/missing handling, and exact one-rounding weighted-price arithmetic. Subsequent review added explicit market-event freshness, forged-report consistency checks and declared source capture windows.
- Two actual PostgreSQL tests passed in `kerrco_quant_test`: immutable evidence, prospective concurrent compare-and-swap/stale-client rejection, retrospective plan denial, durable source-request debits, calibration preregistration, cross-program/relabeled-world reuse rejection, irreversible execution debit and accepted-result reuse. Later follow-up assertions cover large/tiny JSONB values and are also part of the canonical suite.
- Three fixed-source adapter tests passed with synthetic bytes only. Five protected-backup offline controls passed. No focused source test contacted a provider.
- `tests/test_scientific_bridge.py` passed with 189 actual connections: 37 negative/pending protected requests, including INCONCLUSIVE and INVALID reports and eight current lineage holds. Broker/operator inspections returned only the fixed coarse schema, every case remained ineligible, other runtime principals and identity impersonation attempts were denied, and protected request/reservation/audit/hold/calibration history fingerprints stayed unchanged by inspections. Its only new reports are explicitly synthetic INVALID permission fixtures; no positive qualification was manufactured.
- `tests/test_evidence_workflow.py` passed a fresh separately preregistered CLI journey at `.runtime/test/evidence-workflows/6957400987fc45458ebbd9dec4421693/JOURNEY-PROOF.json`: 200 worlds, exactly one execution debit, verified typed report/checksum and cached reuse, independent eight-endpoint Decimal oracle, known-world relabel rejection, large/tiny JSONB values, strict temporal revisions/capture-only history, prospective stop/restart/contamination and stale-version rejection, plus fresh-capture/stale-market feature rejection. The result remains **INCONCLUSIVE_DECLARED_RATES_NOT_ESTABLISHED** with every scientific/live authority flag false.

The new harnesses initially exposed test setup/expectation mismatches: a disposable validator role left NOLOGIN, the newly added calibration-ID array in the bridge contract, a missing disposable operator grant, and the intentionally minimal cached-report receipt. These were corrected before the terminal passes above. Prior synthetic negative fixtures, accepted reports and execution debits remain retained; none were reset or relabeled successful. These focused receipts do not replace the canonical full-suite result.

## Historical offline source recovery follow-up

Development after `a56b96aee0ed84f4dce4c8b842b4d77c341d6133` adds `evidence source-recover CAPTURE_ARTIFACT` and corrects historical generic imports. Explicit request windows are checked at the retained debit/capture times while storage/research rights must remain valid now. Old capture records have no authenticated creator column; recovery preserves their origin as an explicitly unverified transport claim, not authenticated native evidence. No migration or historical record rewrite is required.

Five fixed-source pure tests passed, including the next-day-window/current-rights regression. All-target Clippy with warnings denied passed for `quant-app` and `quant-adapters`. The actual synthetic PostgreSQL/CLI journey `tests/test_source_recovery.py` passed at `.runtime/test/source-recovery/7a6ea1394e124723aaa7bed993b79590/JOURNEY-PROOF.json`. It verifies original capture/availability times, exact repeated proof identity, current-rights denial after a cached success, malformed source bytes, absent/mismatched requests and impossible debit chronology, six retained idempotent failure proofs, and a deliberate restored-object retry that preserves its earlier failure. Raw symlinks, oversized files and a FIFO with no writer are rejected; the FIFO invocations each have a five-second test timeout. Generic historical import remains explicitly operator-declared.

The complete source-request and original source-acquisition histories had identical fingerprints before and after the journey. Provider requests, source debits added by recovery, model requests and broker orders were zero. Only generated synthetic source bytes were used; no actual provider payload or credential was inspected. The first harness run populated a state directory before its ordinary initialization and was rejected before recovery; its fixture/receipts remain retained at `.runtime/test/source-recovery/6697c4709c014f7fb362080a0b4cc5b2`. Initializing the fresh store through the CLI corrected that setup error. These focused checks preceded the separately retained [complete V5 canonical run](V5_VERIFICATION.md).

## Retained failed execution and fresh corrected proof

The first CLI journey in `.runtime/test/evidence-v4-journey` froze and debited its calibration before discovering an analytical floating-number JSONB round-trip identity error. It did not produce an accepted calibration report. Its debit remains spent; the same execution was not retried or relabeled successful.

The fix enables the JSON parser's exact floating round-trip feature and normalizes new evidence envelopes through PostgreSQL JSONB before assigning their artifact identities. It leaves existing strategy, dataset and portfolio identity domains unchanged. New feature contracts reject signed-zero ambiguity. Report acceptance also checks frozen program/runner/seed identities, sample counts, confidence allocation, recomputed binomial bounds, rate dispositions and outcome consistency.

The corrected journey used explicitly different, preregistered calibration/final seed sets and retained its own receipt at `.runtime/test/evidence-v4b-journey/JOURNEY-PROOF.json`:

- Plan `958bb5dd3a81e757b322a79bd902a78facb7118ae0972209bbb53739cc3bdff6` executed the complete declared synthetic program. Its result is **INCONCLUSIVE_DECLARED_RATES_NOT_ESTABLISHED**.
- Artifact `e1e74b6bf8aed774ea705da76b4e4e1da26935c725059948ba866144bec5cc09` loaded with a verified database content checksum and an identical typed report. Repeated execution returned the existing accepted artifact explicitly.
- An independent Python `Decimal`/`math.comb` binomial-tail inversion verified eight reported interval endpoints. The oracle is `tests/reference/check_calibration.py`; it does not call Rust's numerical routines.
- Temporal imports excluded a revision at equal decision/availability time, selected it strictly afterward, excluded quarantined text, and prevented current/corrected BLS capture metadata from entering an earlier decision.
- Recorded prospective stop/restart history remained permanently degraded after a subsequent planned look. The feature CLI produced three strictly prior synthetic observations.
- `NUMERIC-ROUNDTRIP.json` separately verifies `1e18` and `1e-20` through publication, JSONB storage, typed loading, as-of selection and checksum validation.
- Actual provider requests, model calls and broker orders in these journeys: **zero**.

## Protected backup and isolated restore

Before protected all-phases migrations, `scripts/kerrco-protected-backup create pre-all-phases-20261201` captured a consistent database dump and its artifact superset. The dump SHA-256 is `75c8fd0063012839a3be7749a1ccbcc51cab811089b4bc8940244fc53ab2c6d1`. The package contains 166 selected artifact files and five checksummed compressed historical runners, excluding original credential files, raw PostgreSQL data, logs and prior backups.

Actual isolated restore qualification passed at `.runtime/protected/private/restore-proofs/pre-all-phases-20261201-lkm8h76_/RESTORE-PROOF.json`: 33 user tables, two sequences and 278 rows matched between two fresh databases restored from that same dump. The table/sequence fingerprint document SHA-256 is `e8d73fec73115f8707c14eefc19f9930653df0f2bb825e19c7e0d633601d5b61`. Artifact and uncompressed historical runner hashes were checked again. The separate cluster used a random new admin, SCRAM-only private Unix socket, no TCP and no imported runtime roles. It stopped successfully. The original protected authority and its once-only histories were not replaced or reset.

See [the evidence contracts](EVIDENCE.md) and [protected backup operations](../operations/PROTECTED_BACKUPS.md) for scope and limitations.
