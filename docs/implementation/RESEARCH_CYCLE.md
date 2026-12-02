# Finite deterministic research cycle

`orchestration research-cycle INPUT.json` executes one useful, fixed opportunity
template through the existing research service, campaign registry, scheduler,
interpreter and ledger. It creates an unverified mechanism hypothesis, baseline,
every declared DSL variant and a frozen submission packet before any trial runs.
The command exits after one scoped scheduling claim. Capacity pressure returns a
waiting receipt; a later explicit invocation can retry admission. It never claims
an unrelated campaign or creates an endless discovery loop.

The strict `deterministic-research-cycle/1` input declares `template:
"lagged-trend/1"`, `title`, `mechanism`, `failure_conditions`, exact `dataset`,
optional `action_evidence`, exact `catalog`, increasing `windows`, `exposure_bps`,
`execution`, grounded `citations`, `hypothesis_parents`, `campaign_parents`,
`budget`, and optional `validation` metadata. Unknown fields are rejected.

The template has one always-exposed baseline and one close-above-SMA strategy per
declared window. The signal instrument is the alphabetically first universe
symbol; its signal controls the declared allocation across the complete universe.
This is a transparent template convention, with no inferred economic explanation.
All signals use completed bars; the existing simulator executes at a later event.
There are at most seven windows (2–252), eight instruments, 512 input bars and
eight total trials. The budget must declare exactly that trial count and a wall
window of at most 120 seconds. Existing artifact, queue, lease, cancellation and
permanent trial ownership limits also apply.

Catalog identities resolve at each bar's historical availability time. A catalog
first observed today cannot establish an instrument assignment known in a past
backtest. Such a cycle fails durably before hypothesis or trial execution. The
command validates current dataset/catalog/source storage and research rights;
citation excerpts must exactly match retained source records. It never supplies
these records to a model or grants AI disclosure rights.

The cycle identity binds the entire discovery input and loaded executable. For a
fresh campaign, a durable preregistration event follows registration of every
trial and precedes the first attempt. Reused historical evidence retains its
original registration and execution history. Valid bounded inputs that fail preflight retain a failure
finding and event, including failures without any campaign. Malformed inputs are
rejected before persistence. Exact completed repeats reuse the same report and
create zero attempts. Structural duplicates, including renamed identical rules,
retain the original campaign and explicitly identify reused campaign evidence.
Completed campaign reuse creates zero new attempts; an unexecuted retained
campaign can instead be admitted and executed once under its original budget.
Historical receipts remain immutable.

CLI receipts contain metadata and local content hashes. Full campaign reports,
questions and citation excerpts remain in the local research store. They are
exploratory software/research evidence; every receipt keeps `qualified:false`
and `live_eligible:false`. This generated DSL cycle has its own derived complete
program identity, exposed in its frozen packet. The existing simplified
return-world calibration does not qualify this different discovery program.

## Local synthetic fixture

[The constructor](../../tests/reference/write_research_cycle_fixture.py) writes
owned synthetic bars, a synthetic historical catalog, evidence and a cycle input.
It reads only the repository reference fixture and performs no network calls.
Use a namespace unique to the intended fixture, then import through the ordinary
CLI. Retain the resulting dataset/catalog IDs and rerun the constructor with
them; the initial all-zero placeholders deliberately cannot resolve data.

```sh
python3 tests/reference/write_research_cycle_fixture.py /tmp/cycle-fixture --namespace example-1
kerrco import /tmp/cycle-fixture/dataset.json
kerrco catalog evidence /tmp/cycle-fixture/evidence.json
kerrco catalog import /tmp/cycle-fixture/catalog.json
python3 tests/reference/write_research_cycle_fixture.py /tmp/cycle-fixture --namespace example-1 --dataset-id DATASET_ID --catalog-id CATALOG_ID
kerrco orchestration research-cycle /tmp/cycle-fixture/cycle.json
```

For the protected runtime, place inputs in the research-visible public input
directory and invoke its research profile. The catalog is explicitly synthetic;
its early knowledge timestamps do not claim historical evidence for real assets.
No scientific review, calibration approval, model request or order is generated.

## Scheduling and synthesis

`orchestration schedule-template CAMPAIGN --not-before UNIX --wall-seconds 120`
returns an unpersisted `research-schedule/1` policy with exactly one admission
attempt and a finite deadline. Save the `policy` field and pass it to the existing
`orchestration schedule` command. Ordinary `orchestration step` admits at most one
due campaign per invocation; an operator can choose an external timer cadence.
This template does not install or activate a background service.

`orchestration weekly-synthesis --as-of UNIX` creates a durable metadata report
for `(as_of - 7 days, as_of]`. The cutoff must not be in the future. One bounded,
read-only repeatable-read snapshot returns at most 200 findings and 200 campaign
events, with omitted counts. Fresh, reused, failed and unexecuted trial outcomes
come from immutable terminal events, so rereading an old campaign does not
create fresh evidence. Arbitrary source text and licensed excerpts are omitted;
schema/outcome fields have bounded formats, identities require digest shapes,
oversized records are flagged and total report bytes are capped at one MiB.
The result includes retained failure/duplicate events without profit ranking,
adaptive parameters, private validation queries or provider requests.
Backpressure returns a waiting receipt; its campaign preregistration remains
durable, but no separate waiting event is written.

## Optional independent submission

The default cycle prepares only a frozen local packet. Explicit
`--submit-frozen-request --submission-review REVIEW_ID` additionally requires an
exact `FrozenConfirmation` in `validation`, matching the packet's entire
candidate list, runner, search manifest and derived complete program identity.
An actual independent operator must already have approved a Phase 4 **software**
gate proposal for component `research-cycle-submission`, the loaded build, and
both exact packet hash and request ID in its evidence list.

The command verifies those public review records before new research runs, then
uses only the existing submission gateway after durable campaign completion. It
does not approve a submission, allocate a private attempt, inspect a partition,
reserve or run protected validation, infer a scientific result, or issue capital
authority. Request metadata may be added after discovery without changing its
frozen trial program; it cannot alter that program's candidates or identity.
Every native model body independently still requires its exact operator request
approval and current approved sources.

The [implementation](../../crates/quant-adapters/src/orchestration_cli/research_cycle.rs)
has pure bound/program-binding checks and a dedicated PostgreSQL regression for
preregistration ordering, actual finite execution, exact/renamed duplicates,
durable failures, historical catalog denial, expired citations and bounded safe
synthesis. These synthetic tests provide no market-assumption or fill-domain
approval.
