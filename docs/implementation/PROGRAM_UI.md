# Read-only program console

The local dashboard exposes [Program operations](http://127.0.0.1:8788/program)
and eleven sections: campaigns, schedules, model requests, model budget ceilings,
catalog snapshots, phase gates, data restrictions, evidence artifacts,
prospective monitors, execution lanes, and retained execution incidents.

Each section has a table and JSON endpoint, for example `/program/campaigns` and
`/api/program/campaigns`. `/api/program` returns the bounded metadata bundle.
Every relation comes from a compiled section allowlist. Queries return at most
the latest 100 records; the cards display `100+` when that display bound is met,
without claiming an exact total. Host restrictions, escaping, no-store headers,
content security policy and the read-only database principal remain in effect.

[Migration 18](../../migrations/research/0018_program_read_models.sql) defines
explicit `quant_public.program_*` security-barrier views. They omit original
source text, evidence payloads, model prompts/responses/proposal records, broker
account IDs and balances, order payloads, signing material and authority receipt
documents. Restriction and incident reasons remain available through their
authorized operator CLI; the web interface shows retained identities, status,
time and sequence. A separate read model for model budget ceilings exposes
estimated spend and retained reservations, which are overlapping controls rather
than separate provider bills.

The monitor section shows registration and event metadata. It does not infer
health, drift, qualification, or eligibility from counts. The execution section
shows a lane's journal version and operating state without establishing that an
offline fixture connected to a broker. Gate receipts distinguish software scope
from scientific and capital authority. Every research/evidence record remains
explicitly unqualified; these views do not implement a promotion action.

The interface uses GET routes only. Research registration, source acquisition,
provider enabling, policy review, cancellation, broker recovery and authority
actions stay in their separate CLI/process boundaries. No UI button can place an
order, call a model, modify a policy, approve a gate or consume private validation
data.
