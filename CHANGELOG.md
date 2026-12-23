# Changelog

All notable changes to this project will be documented here.

Format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).  
Versioning follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

## [2.2.2] — 2026-12-23

Security updates for the bundled SQLite, OpenSSL and other dependencies.

**Upgrade note:** timestamps sent to the hub must be valid RFC 3339. Malformed ones, such as `2026-3-4T1:3:0Z`, and dates past the year 9999 used to be accepted in JSON and are now rejected. Existing databases need no change.

### Security

- Upgrade `sqlx` to 0.9 and `rusqlite` to 0.43, which bundle a patched SQLite, and refresh `openssl`, `serde_json`, `url` and `quinn-udp`. `cargo audit` reports no known vulnerabilities.
- Update `rustix`, `hyper` and `pin-project-lite` to clear an unsoundness notice, an abandoned crate and a yanked version.
- Replace the unmaintained `chrono` crate with `time`, behind the new `apex-edge-clock` crate. Stored and sent timestamps keep their exact format.
- `make audit` and CI now fail on audit notices as well as vulnerabilities.

### Removed

- Unused dependencies in the API and contracts crates, fake-hq and synthetic-journey.

## [2.2.1] — 2026-11-03

Payment and return safety fixes, trusted approval authorization, and dependency security updates.

**Upgrade note:** identity providers must issue a signed `roles` array for manager, supervisor, or admin approval access. Missing roles no longer grant privilege.

### Fixed

- Refunds persist a stable operation identity and reserve the return balance before provider calls; retry after provider acceptance and local failure cannot create a second provider operation. Refund rows and totals commit together.
- Concurrent retries of one POS command are serialized within the active hub before checking the durable response cache.
- Stripe recovery cancels uncaptured authorizations and refunds succeeded captures; pending provider refunds remain unresolved until confirmed.
- Approval grant/deny requires a trusted manager, supervisor or admin role, or an appropriately scoped API token. Requester and approver identities come from authentication; self-approval is rejected. Ordinary sessions cannot mint privileged admin tokens. Identity providers must issue a signed `roles` array; missing roles do not grant privilege.
- Receipted return quantities and paid values come from the original order, with cumulative limits across returns and exact partial-return rounding. Client price/tax overrides are ignored. Paid and refund-pending returns cannot be voided.

### Security

- Refresh compatible locked dependencies to address current certificate-verification and unsoundness advisories and remove yanked versions.

## [2.2.0] — 2026-10-19

"Ride it out": the hub now gets through a long internet outage without anyone stepping in, and
every sale, return and Z-report is queued for HQ in the same transaction that records it. Upgrade
notes are marked inline below.

### Changed

- Outbox: a delivery that never reaches its destination (connection refused, DNS failure,
  connect timeout) no longer counts toward `APEX_EDGE_OUTBOX_MAX_ATTEMPTS`. It keeps retrying on
  the usual backoff (5s doubling to 320s) and drains on its own once the link is back. Before,
  the default budget ran out after about 21 minutes, so every sale from the start of a longer
  outage was dead-lettered and needed a manual requeue. HTTP errors and rejections still count
  and still dead-letter. New column `outbox_delivery_attempts.unreachable_attempts` (default `0`,
  added on startup) and new outcome `unreachable` on
  `apex_edge_outbox_dispatch_attempts_total{destination,outcome}`. **Upgrade note:** alerts that
  relied on dead-letters to notice an unreachable destination should watch
  `apex_edge_outbox_queue_depth{state="pending"}` or the `unreachable` outcome instead.
- Release workflow: a tag without a matching `CHANGELOG.md` section now fails before anything is
  built, instead of publishing placeholder release notes.
- README opens with who ApexEdge is for, what breaks in a store without it, and how it handles
  each failure, with an animation of tills selling through an outage.
- Bump `async-trait` 0.1.89 → 0.1.92 so clippy on Rust 1.99 passes.

### Fixed

- Finalize wrote the order ledger row and the outbox row as two separate writes, so a crash
  between them left a sale recorded locally that HQ never received. Both are now one SQLite
  transaction. If queueing fails, finalize returns `ORDER_LEDGER_FAILED` and flags the card
  payment for reversal; it no longer returns `OUTBOX_FAILED`.
- `finalize_return` and `close_till` had the same gap. The return or shift row and its HQ
  submission are now written together, and failures surface as `RETURN_FINALIZE_FAILED` /
  `SHIFT_CLOSE_FAILED` instead of `OUTBOX_FAILED`. Returned items are restocked only after the
  return is committed.

### Security

- Bump `quinn-proto` 0.11.16 → 0.11.19 (RUSTSEC-2026-0338 to RUSTSEC-2026-0342) and `rustls`
  0.23.45 → 0.23.46 (RUSTSEC-2026-0346 to RUSTSEC-2026-0349).

## [2.1.0] — 2026-09-28

"Tell the truth": closes the gaps found after 2.0.0. Security defaults no longer rely on public
values (session signing secret, CORS, pairing codes), VAT-inclusive pricing is correct end to
end, webhooks can be signed, aarch64 packages ship, docs match the code, and the POS simulator
shows store operations beyond a sale. Upgrade notes are marked inline below.

### Added

- POS simulator **Store Ops** tab: open/close the till with an X report, park and recall carts,
  and return the last sale against its original order. The open shift survives tab switches and
  page reloads.
- aarch64 Linux `.deb`/`.rpm` release packages, built on GitHub's native `ubuntu-24.04-arm`
  runner, with a matching CI job that builds the arm64 release binary on every push/PR.
- Signed webhook delivery: an outbox destination with `config.signing_secret_env` gets every
  delivery signed with HMAC-SHA256 over `"{timestamp}.{body}"` (`x-apexedge-timestamp`,
  `x-apexedge-signature` headers). A named but unset secret fails closed (retry, then DLQ) instead
  of sending unsigned. New metric `apex_edge_outbox_signing_total{destination,outcome}`.

### Fixed

- VAT-inclusive tax rules were priced as exclusive: the tax was added on top of a price that
  already contained it (11.00 at 10% VAT charged 12.10), while fiscal records marked the line
  inclusive. Cart pricing now honours `TaxRule.inclusive`, and a `tax_inclusive` flag travels
  with each line through the cart, order ledger, HQ payload, returns, and fiscal transactions
  (new `order_lines`/`return_lines` columns, default `false`). POS clients returning inclusive
  lines should send `tax_inclusive: true` on `return_line_item`.
- Time clock: `clock_in` rejects an associate who is already clocked in (`ALREADY_CLOCKED_IN`)
  instead of opening a second overlapping entry, and both `clock_in`/`clock_out` reject a blank
  `associate_id` (`INVALID_ASSOCIATE_ID`). First API-level tests for the time clock.
- Shifts: `open_till` rejected with `SHIFT_ALREADY_OPEN` now returns the open shift's `shift_id` in
  the payload, so a register that restarted mid-shift can find and close its own till.
- Behavioural tests for the four POS commands that had none: `apply_manual_discount`,
  `list_parked_carts`, `transfer_stock`, and `adjust_stock`.

### Security

- `POST /auth/pairing-codes` was open to anyone who could reach the hub. It now requires a
  loopback peer (an operator on the hub machine) or an API token with the `pairing`, `admin`, or
  `*` scope; everything else gets `403`. **Upgrade note:** tooling that mints pairing codes from
  another machine or through a proxy needs a `pairing` token.
- CORS no longer defaults to allowing every origin. With `APEX_EDGE_ALLOWED_ORIGINS` unset, only
  localhost origins (any port) get CORS grants, so a web page an employee visits cannot drive the
  hub's public auth endpoints. **Upgrade note:** browser-based POS clients served from another
  host must now be listed. New metric `apex_edge_cors_mode{mode}`.
- Auth no longer falls back to the public `dev-hub-secret` for signing device sessions and admin
  API tokens. Without `APEX_EDGE_AUTH_SESSION_SIGNING_SECRET`, the hub loads or generates a random
  secret in `apex_edge_session.key` next to the database (`APEX_EDGE_AUTH_SESSION_KEY_PATH`
  overrides; owner-only on Unix), so restarts keep devices paired. A truncated key file stops
  boot. **Upgrade note:** hubs that ran without the env var will issue new tokens; registers must
  pair again once. New metric `apex_edge_auth_signing_secret_source{source}`. With auth disabled
  or an in-memory database, no key file is touched and the secret is random per process.
- `APEX_EDGE_BIND` sets the listen address (default `0.0.0.0:3000`).
- Bump `rustls` 0.23.37 → 0.23.45 (RUSTSEC-2026-0285: TLS 1.3 handshake messages accepted
  across encryption level boundaries), affecting the TLS/mTLS listener.

### Removed

- The unused `apex-edge-adapters-tax` and `apex-edge-adapters-cloud` crates, the `TaxQuote*`
  contract types, and the never-emitted `apex_edge_tax_quote_*` / `apex_edge_cloud_connector_*`
  metric names.

### Changed

- Docs now match the code: the payment adapter diagram and README list the providers that exist
  (no Adyen), the fiscal crate lists Fiskaly, the tax and cloud adapter crates are marked as not
  wired into the hub, the packaging README describes the real release matrix, and the failover
  runbook covers carrying over the session signing secret, hub identity, and TLS files.
- Release workflow: GitHub release notes are now the matching `CHANGELOG.md` section for the
  tag instead of GitHub's auto-generated commit list (falls back to a pointer at the changelog
  when the section is missing).

## [2.0.0] — 2026-08-23

"Prove It": turns the dormant adapter crates into live, verifiable code paths — real card
payments, real receipt printing, multi-jurisdiction fiscalization — plus the security,
identity, and release-engineering work that lets a stranger actually run this thing. Every
integration below has a zero-cost, zero-hardware verification path.

### Added

- **Payments are real.** `PaymentProvider` redesigned as async `authorize`/`capture`/`void`/
  `refund` with partial approvals, timeouts, and provider-side idempotency keys, wired into
  `AddPayment`/`RefundTender`. `SimulatedTerminalProvider` (deterministic approve/decline/
  timeout/partial/reversal, no hardware) and `StripeTerminalProvider` (server-driven REST
  against a `simulated-wpe` reader) are both available; a new `payment_intents` table plus a
  background reversal loop guarantee a sale that's captured-but-never-finalized gets voided,
  not lost. Metrics: `apex_edge_payment_attempts_total`, `_duration_seconds`,
  `_reversals_total`, `_reversals_pending`.
- **Printing is real.** ESC/POS and Star Line Mode encoders with TCP 9100, Windows raw-port,
  and in-repo `CaptureSink` transports. New `tools/virtual-printer` decodes the byte stream and
  renders the receipt as text/PNG so anyone cloning the repo sees output with no device. New
  `PrintDocument` POS command plus cash-drawer kick on finalize. Metric:
  `apex_edge_hardware_operations_total`.
- **Fiscal compliance is real, for seven jurisdictions.** `FiscalProvider` redesigned around a
  full fiscal transaction (line items, tax rates, tenders, transaction type), with an offline
  sign-later queue so a TSE outage never blocks checkout (`apex_edge_fiscal_queue_depth`,
  `_sign_later_total`). `FiskalyProvider` covers DE/AT/ES/IT/FR/PT/SE against the free sandbox
  with RKSV and VeriFactu QR generation. Vendor-free, fully unit-tested exports: DSFinV-K
  cash-point-closing (triggered off `CloseTill`) and EN 16931 UBL/CII with XRechnung and
  Factur-X profiles, Schematron-validated in tests.
- **Outbox fan-out.** `outbox_destinations` and `outbox_delivery_attempts` activated: durable
  per-destination delivery with independent backoff and a dead-letter queue, so one broken
  Peppol/KSeF endpoint can't stall HQ delivery or silently drop a submission.
- **Real hub identity.** `resolve_hub_identity` replaces the hardcoded `Uuid::nil()` store id:
  `APEX_EDGE_STORE_ID`/`APEX_EDGE_REGISTER_ID` win when set and are persisted (`hub_identity`
  table), otherwise the hub reuses whatever it generated on first boot.
- **Auth is on by default.** `APEX_EDGE_AUTH_ENABLED` now defaults to `true` (opt out, not
  in); API token scopes (`required_scope_for_path`/`token_scopes_allow`) are enforced on every
  request, not just stored.
- **TLS and mTLS.** Optional HTTPS listener (`APEX_EDGE_TLS_CERT_PATH`/`KEY_PATH`) via
  `axum-server` + `rustls`; setting `APEX_EDGE_TLS_CLIENT_CA_PATH` additionally requires and
  verifies a client certificate before the handshake completes. Plain HTTP remains the default
  so local dev and CI are unaffected. Metric: `apex_edge_tls_enabled{client_auth}`.
- **Rate limiting** on `/auth/*` and `/pos/*`, sliding 60s window per client IP
  (`APEX_EDGE_RATE_LIMIT_AUTH_PER_MINUTE`/`_POS_PER_MINUTE`, either disable with `0`). Metrics:
  `apex_edge_rate_limit_decisions_total`, `_rejected_total`.
- Cross-platform release workflow (`.github/workflows/release.yml`): tag-triggered Linux
  `.deb`/`.rpm` and Windows `.msi` builds with checksums, published as a GitHub Release.

### Changed

- `apex-edge/src/main.rs` no longer hand-rolls auth settings or hardcodes identity/rate-limit
  config — it now calls the real `AuthSettings::from_env()`, `resolve_hub_identity`, and
  `RateLimitSettings::from_env()` that the API/storage crates already provided.
- Both the plain-HTTP and TLS listeners now serve via
  `into_make_service_with_connect_info::<SocketAddr>()`; rate limiting depends on
  `ConnectInfo` and was previously never receiving it.
- `docs/architecture/README.md` and `docs/runbook/README.md` updated for hub identity,
  TLS/mTLS, rate limiting, and auth-on-by-default (new architecture §42).
- Migrated cert/key loading from `rustls-pemfile` (unmaintained, RUSTSEC-2025-0134) to
  `rustls-pki-types`'s `PemObject` trait directly.

### Removed

- Orphaned, unimported frontend panels: `CheckoutPanel.tsx`, `LookupPanel.tsx`,
  `DocumentsPanel.tsx`.

### Fixed

- `crates/storage/src/lib.rs` was missing the `gift_cards` module declaration (dropped when
  other modules were inserted alphabetically around it) — the sole compile break blocking this
  release.
- `.github/workflows/smoke-release.yml` now pins `APEX_EDGE_AUTH_ENABLED=false` and a nil
  `APEX_EDGE_STORE_ID`/`REGISTER_ID` so the Docker smoke test keeps working now that both
  default differently.

## [1.2.0] — 2026-08-03

"Activation": wires the Fiscal, Gift Card, and Loyalty domain/adapter crates — built and
unit-tested since `[1.0.0]`/`[0.9.0]` but never called from the running binary — into the
live `PosCommand` surface, plus closes release-hygiene debt (security advisories, changelog
and version drift) blocking the project's own quality gates.

### Added

- Fiscal receipt signing wired into `FinalizeOrder`: env-selected `FiscalProvider`
  (`APEX_EDGE_FISCAL_PROVIDER`, default `noop`; `de_tse` opt-in via
  `APEX_EDGE_FISCAL_DE_TSE_CONFIGURED`), called before any ledger/outbox/stock mutation so a
  misconfigured regulated provider fails the whole finalize closed. Signed receipts persist
  as `fiscal_provider`/`fiscal_id`/`fiscal_signature` on the order row.
- Gift cards wired into POS commands: `IssueGiftCard`, `ActivateGiftCard`, `ReloadGiftCard`,
  `RedeemGiftCard`. Redemption debits the card and records a `gift_card` tender on the cart
  in one atomic step. Balance/state mutations use guarded atomic SQL (`UPDATE ... WHERE
  balance_cents >= ?`) so concurrent redemptions against the same card can never overdraw.
- Loyalty wired into POS commands: `EarnLoyaltyPoints`, `RedeemLoyaltyPoints`, plus automatic
  point earning on `FinalizeOrder` for any cart with an attached customer (best-effort — a
  loyalty storage hiccup never fails an already-persisted sale). Redemption records a
  `loyalty` tender on the cart. Conversion rates configurable via
  `APEX_EDGE_LOYALTY_CENTS_PER_POINT` / `APEX_EDGE_LOYALTY_CENTS_PER_REDEEMED_POINT`.
- Fiscal, gift card, and loyalty observability metrics:
  `apex_edge_fiscal_receipt_duration_seconds`, `apex_edge_gift_card_operation_duration_seconds`,
  and `apex_edge_loyalty_operation_duration_seconds` histograms alongside the existing
  `_total` counters (all labelled by `operation`/`provider` and `outcome`).
- OpenAPI coverage for the new gift card / loyalty response schemas (`GiftCardInfo`,
  `LoyaltyAccountInfo`) and an updated `/pos/command` description covering the new commands.

### Changed

- `crates/api/src/openapi.rs` `info.version` now tracks the real release version
  (`APEX_EDGE_RELEASE_VERSION`) instead of a stale hardcoded `"0.7.0"`.
- `docs/runbook/README.md` de-pinned from "v0.1.0 Internal Alpha" language to a
  version-agnostic release/deployment runbook.
- `docs/architecture/README.md` §28 (Gift Cards and Loyalty) and §32 (Fiscal Provider
  Boundary) rewritten from "reserved for future wiring" to describe the live command flow.

### Fixed

- `cargo audit` advisories: bumped `metrics-exporter-prometheus` (`0.13` → `0.15`, resolving
  the `crossbeam-epoch` advisory) and updated `quinn-proto` in the lockfile.
- `sqlx` was decoding `NULL` SQLite `TEXT` columns as `Some("")` instead of `None` for
  `Option<String>` payment/fiscal fields when read via `.ok()`; `row_to_order` now uses
  `try_get` directly so `NULL` round-trips as `None`.
- Backfilled missing `## [1.0.0]` and `## [1.1.0]` changelog sections: both releases were
  tagged without ever splitting their content out of `[Unreleased]`.

### Migrations

- Additive `orders.fiscal_provider` / `orders.fiscal_id` / `orders.fiscal_signature` columns.
- Additive `gift_cards.store_id` column (reporting only; `code` stays globally unique so
  cards remain redeemable at any store).

## [1.1.0] — 2026-06-18

"Edge Store Brain": real-time inventory, multi-register coordination, and continuity hardening
for concurrent-register stores.

### Added

- Edge Store Brain: real-time inventory ledger (`inventory_state` + `stock_reservations`) that prevents oversell across concurrent registers via atomic guarded reservations, with live `available_to_sell` surfaced on catalog APIs and `StockChanged` stream events.
- HQ reconciliation by delta-ledger rebase: `reconcile_inventory_levels` keeps active reservations and unreflected local activity while rebasing the HQ baseline, with drift auditing.
- Multi-register coordination: register presence tracking (`GET /pos/registers`, `RegisterPresence`), safe parked-cart handoff (`claim_parked_cart`, `CartHandoff`), and cross-register returns lookup (`GET /pos/returns/lookup`).
- Continuity hardening: bounded sync staleness + degraded-mode flag on `GET /sync/status` and the POS UI, reservation TTL sweeper with crash recovery, and stream resnapshot via a bounded history ring (`since` replay) plus a `GET /pos/snapshot` full-state endpoint.
- OpenAPI coverage for the new real-time endpoints (`/pos/registers`, `/pos/snapshot`, `/pos/returns/lookup`) plus `register_id`/`since` parameters on `/pos/stream` and `/pos/events`.
- Inventory/continuity observability metrics: `apex_edge_inventory_reservations_total`, `apex_edge_inventory_oversell_prevented_total`, `apex_edge_inventory_reconcile_total`, `apex_edge_inventory_reconcile_duration_seconds`, `apex_edge_inventory_drift_total`, `apex_edge_inventory_reservations_expired_total`, `apex_edge_register_presence`, `apex_edge_cart_handoff_total`, `apex_edge_sync_staleness_seconds`, and `apex_edge_edge_degraded_mode`.

### Migrations

- `021_inventory_ledger.sql` and `021_inventory_ledger.down.sql` (real-time inventory ledger + reservations).
- Additive `parked_carts.recalled_by_register_id` column for safe cross-register cart handoff.

## [1.0.0] — 2026-05-01

"GA foundations": payment, tax, hardware, cloud, and fiscal adapter crates; store operations;
gift cards and loyalty domain logic; multi-destination outbox; GDPR admin routes; and first-run
packaging scaffolding.

### Added

- Payment provider adapter crate with `PaymentProvider`, `CashPaymentProvider`, and hosted terminal reference implementations for Stripe Terminal and Adyen Terminal.
- POS payment metadata fields for provider payment ids, entry method, and tip amounts, preserved through cart state, order ledger, receipts, and HQ submission payloads.
- Payment observability metrics: `apex_edge_payment_attempts_total` and `apex_edge_payment_duration_seconds`.
- Tax provider adapter crate with `TaxProvider`, internal stacked-tax/VAT quoting, and hosted Avalara/Stripe Tax reference implementations.
- ISO-minor-unit currency rounding helpers for 0-, 2-, and 3-decimal currencies.
- Tax observability metric names: `apex_edge_tax_quote_total` and `apex_edge_tax_quote_duration_seconds`.
- Hardware adapter crate with receipt printer, cash drawer, barcode scanner, scale, and customer-display traits plus sidecar-friendly reference implementations.
- Hardware observability metric names: `apex_edge_hardware_operations_total` and `apex_edge_hardware_operation_duration_seconds`.
- Suspended sale POS commands (`park_cart`, `recall_cart`, `list_parked_carts`), time-clock commands (`clock_in`, `clock_out`), register-layout contracts, and store-operation metric names.
- Local-first gift card state machine and loyalty provider trait with local earn/redeem implementation.
- Gift card and loyalty metric names: `apex_edge_gift_card_operations_total` and `apex_edge_loyalty_operations_total`.
- Cloud connector adapter crate with hosted connector references for Shopify, NetSuite, QuickBooks, Xero, and HMAC-signed generic webhooks.
- Multi-destination outbox destination and delivery-attempt schema.
- Third-party API token route (`POST /admin/api-tokens`), inbound connector webhook route (`POST /webhooks/:connector_id`), and OpenAPI coverage for both routes.
- Stock operation POS commands (`receive_stock`, `transfer_stock`, `adjust_stock`) with durable stock movement ledger rows and outbound outbox events.
- Fiscal provider adapter crate with NoOp default and DE-TSE reference implementation.
- GDPR customer export and pseudonymising erase admin routes.
- First-run `apex-edge init` mode and release packaging scaffold for MSI/deb/rpm/pkg work.
- `tools/conformance` deployment probe for health, readiness, and OpenAPI checks.

### Migrations

- `015_payment_provider.sql` and `015_payment_provider.down.sql`.
- `016_store_operations.sql` and `016_store_operations.down.sql`.
- `017_gift_cards_loyalty.sql` and `017_gift_cards_loyalty.down.sql`.
- `018_outbox_destinations.sql` and `018_outbox_destinations.down.sql`.
- `019_api_tokens_webhooks.sql` and `019_api_tokens_webhooks.down.sql`.
- `020_stock_movements.sql` and `020_stock_movements.down.sql`.

### Notes

- At the time these two releases were tagged (`v1.0.0`, `v1.1.0`), this changelog was not updated with matching version headings — all of the above stayed under `[Unreleased]`. This entry backfills that gap; no code changed as part of the backfill.
- The adapter crates listed above (payment, tax, hardware, cloud, fiscal) and the gift card/loyalty domain crates shipped as tested library code in this release but were not yet called from the running `apex-edge` binary. See `[1.2.0]` for Fiscal, Gift Cards, and Loyalty activation.

## [0.7.0] — 2026-04-29

### Added

- Durable order ledger tables (`orders`, `order_lines`, `order_payments`) with rollback migration and storage/API tests.
- Read-only order APIs: `GET /orders` and `GET /orders/:id`.
- Order finalization metrics: `apex_edge_orders_finalized_total`, `apex_edge_orders_lookup_total`, and `apex_edge_orders_ledger_write_duration_seconds`.

### Changed

- Finalized sales are persisted locally before outbox/document work.
- X-report, cash count, close-till responses, and HQ shift submissions now compute cash sales/refunds from ledger facts instead of reporting movement-only cash.
- OpenAPI, HTTP route labels, metrics docs, and architecture route ownership were refreshed for the expanded surface.

### Migrations

- `014_order_ledger.sql` and `014_order_ledger.down.sql`.

---

## [0.6.0] — 2026-04-19

"Retail complete". Turns ApexEdge from a checkout-focused hub into a full day-of-store
back-office: returns & refunds, till & shift management, supervisor approvals,
tamper-evident audit, real-time push to POS, HA-ready topology, and first-class
OpenAPI + SLO observability. All features are offline-first and gated by the
existing outbox.

### Added

#### Flagship features

- **Returns & refunds** (`crates/domain/src/returns.rs`, `crates/storage/src/returns.rs`, `crates/api/src/returns_handler.rs`)
  - Receipted and blind return paths with a dedicated state machine.
  - New `PosCommand`s: `start_return`, `return_line_item`, `refund_tender`, `finalize_return`, `void_return`.
  - Blind returns gated by the new supervisor-approval primitive.
  - `HqReturnSubmissionEnvelope` pushed through the existing outbox with deterministic checksum.
  - Metrics: `apex_edge_returns_total`, `apex_edge_return_duration_seconds`, `apex_edge_refund_tender_total`.
  - Migration `010_returns.sql` (+ rollback).
- **Till & shift management** (`crates/domain/src/shifts.rs`, `crates/storage/src/shifts.rs`, `crates/api/src/shifts_handler.rs`)
  - One open shift per register (unique partial index). Open till, paid-in, paid-out, no-sale, cash count, X-report, close-till.
  - Approvals required for high-value cash movements and large close-of-drawer variance.
  - `HqShiftSubmissionEnvelope` (Z-report) flows through the outbox.
  - Metrics: `apex_edge_shifts_total`, `apex_edge_shift_variance_cents`, `apex_edge_cash_movements_total`.
  - Migration `011_shifts.sql` (+ rollback).
- **Supervisor approvals** (`crates/storage/src/approvals.rs`, `crates/api/src/approvals.rs`)
  - `POST /approvals`, `GET /approvals/:id`, `POST /approvals/:id/grant|deny`.
  - Expiring pending approvals; wired into returns, voids, cash movements, manual discounts.
  - Metrics: `apex_edge_approvals_total`, `apex_edge_approval_wait_duration_seconds`.
  - Migration `013_approvals.sql` (+ rollback).
- **Tamper-evident audit log** (`crates/storage/src/audit.rs`)
  - Hash-chained via HMAC-SHA256 keyed by per-hub `AUDIT_KEY`.
  - `GET /audit/verify` re-walks the chain and returns `{ok, checked, first_bad_id, reason}`.
  - Metrics: `apex_edge_audit_chain_verifications_total`, `apex_edge_audit_chain_length`, `apex_edge_audit_records_total`.
  - Migration `012_audit_chain.sql` (columns applied idempotently in Rust).
- **Real-time POS push** (`crates/api/src/stream.rs`)
  - `GET /pos/stream` (WebSocket) with SSE fallback at `GET /pos/events`.
  - Per-store broadcast fanout with monotonically-sequenced envelopes.
  - Event kinds: `cart_updated`, `approval_requested`, `return_updated`, `shift_updated`, `document_ready`, `sync_progress`, `price_updated`.

#### HA & operations

- **Standby mode** (`crates/api/src/role.rs`)
  - `APEX_EDGE_STANDBY=1` flips the hub into read-only mode.
  - `standby_guard_middleware` rejects writes with `503 + Retry-After: 30 + X-ApexEdge-Role: standby`.
  - Every response is now tagged with `X-ApexEdge-Role`.
  - Metric: `apex_edge_role{role=...}`.
- **Failover / DR runbook** (`docs/runbook/failover.md`)
  - Three operator playbooks: box recovery, disaster recovery (Litestream restore from object store), optional on-LAN standby for high-volume stores.
  - Deployment-agnostic: runs on whatever the store already uses (bare metal, VM, container, systemd).
- **Migration rollback matrix** (`crates/storage/migrations/*.down.sql`, `crates/storage/tests/migration_rollback_matrix.rs`)
  - Every v0.6.0 migration has a `.down.sql` and a forward→back→forward integration test.

#### Developer experience

- **OpenAPI 3.1 + Swagger UI** — `GET /openapi.json` and `GET /docs`.
- **SLO dashboard** — `observability/grafana/dashboards/slo-synthetic.json` with success ratio, error budget, synthetic latency, role, replication lag, returns/shifts/approvals breakdowns.
- **Continuous synthetic probe** — `tools/synthetic-journey` runs a read-only golden path against any hub on a fixed cadence, exposing `apex_edge_synthetic_journey_*` metrics. Run with `make smoke-loop`.
- **Crash-recovery proptest** — `crates/storage/tests/crash_recovery_proptest.rs` randomly SIGKILLs between outbox + audit operations and asserts post-replay invariants (idempotent inserts, delivered-stays-delivered, chain verifies).

### Changed

- `AppState` gained `stream: StreamHub` and `role: HubRole`; both are wired through the router and all tests.
- `audit::record` now transactional, prepending `prev_hash`, `hash`, `hub_key_id` to every entry.
- Main bootstrap loads the audit signing key from `APEX_EDGE_AUDIT_KEY_PATH` or `APEX_EDGE_AUDIT_KEY_SECRET`, or generates one and persists it.

### Migrations

- `010_returns.sql`, `011_shifts.sql`, `012_audit_chain.sql`, `013_approvals.sql` — all additive, idempotent, and ship with `.down.sql` rollbacks.

### Upgrade notes

- Set `APEX_EDGE_AUDIT_KEY_PATH=/data/audit.key` (recommended) or `APEX_EDGE_AUDIT_KEY_SECRET`. On first boot the hub will generate one.
- POS clients should handle `503 + X-ApexEdge-Role: standby` and show a maintenance banner during failover.
- For disaster recovery, run a WAL-shipping sidecar (Litestream is the reference impl) against the existing SQLite file; see `docs/runbook/failover.md`.

---

## [0.5.0] — 2026-03-27

Completes checkout command coverage with idempotent POS command handling, manual promo lifecycle commands, synced coupon definitions, and cart-state customer enrichment.

### Added

#### Runtime

- **Completed checkout command set** — implemented `apply_promo`, `remove_promo`, and `void_cart` handlers in `/pos/command` with full state validation and pricing recalculation.
- **POS idempotency replay** — `/pos/command` now checks persisted idempotency responses and replays prior successful responses for repeated keys.
- **Coupon definition validation path** — `apply_coupon` now validates synced `CouponDefinition` records and eligibility before accepting coupon application.
- **Customer-enriched cart state** — `CartState` now includes `customer_name` and `customer_code` when a customer is attached.

#### Storage

- **Coupon definitions schema** — added migration `009_coupon_definitions.sql` with storage APIs to upsert and fetch coupon definitions by code.

#### Sync

- **Coupons ingest support** — `run_sync_ndjson` now applies `coupons` entities into local storage instead of skipping them as unknown.

#### Quality

- Added behavioral tests for `void_cart`, `apply_promo`/`remove_promo`, idempotency replay, coupon ingestion, coupon eligibility rejection on exhausted limits, and cart customer enrichment.
- Added domain tests covering non-zero discount behavior for `BuyXGetY` and `PriceOverride` promotion types.

#### Documentation

- Updated `docs/architecture/README.md` with a new checkout command completion section and refreshed sync entity coverage to include coupons and print templates.

### Changed

- `BuyXGetY` and `PriceOverride` promotion types now produce real discounts in the promo engine instead of always resolving to zero.
- Pricing pipeline now applies explicitly-selected manual promos in addition to automatic promotions.

---

## [0.4.0] — 2026-03-18

Hardens northbound checkout/document behavior and adds production-ready observability tooling and coverage across backend and frontend.

### Added

#### Runtime

- **Checkout and document hardening** — strengthened POS finalize/document flow and northbound contract behavior.
- **Local observability stack** — added Prometheus + Grafana docker stack with provisioned dashboards and recording rules.
- **Frontend request journey tracking** — added per-request journey tracing in simulator API client and UI summaries.

#### Quality

- Added observability stack validation test coverage and expanded frontend/backend behavioral tests.

#### Documentation

- Updated `README.md`, `docs/architecture/README.md`, and `docs/runbook/README.md` with observability setup, behavior ownership, and operational guidance.

---

## [0.3.0] — 2026-03-16

Adds local hub auth with device trust and integrates the POS simulator into strict auth mode.

### Added

#### Runtime

- **Hub auth endpoints** — added pairing/session endpoints:
  `POST /auth/pairing-codes`, `POST /auth/devices/pair`,
  `POST /auth/sessions/exchange`, `POST /auth/sessions/refresh`,
  and `POST /auth/sessions/revoke`.
- **Auth middleware and principal context** — protected northbound routes now require
  valid hub session + trusted device when auth is enabled; principal context is attached
  for handler use and audit events.
- **Token exchange model** — external associate token validation and hub-issued access/refresh
  session tokens with refresh rotation and revoke support.
- **Device trust via pairing code** — one-time, short-lived, attempt-limited pairing flow with
  trusted device enrollment.

#### Storage

- **Auth persistence schema** — added `trusted_devices`, `device_pairing_codes`,
  `auth_sessions`, and `associate_identities` with indexed lookups for auth flows.

#### Frontend Simulator

- **Strict auth-only mode** — simulator blocks protected operations until pairing + sign-in completes.
- **Auth bootstrap UI** — connection panel now supports associate/store/device inputs,
  mock token secret, `Pair & Sign In`, auth status, and `Sign Out`.
- **Auth transport wrapper** — protected API calls include bearer token, perform single refresh/retry on `401`,
  and reset auth state on refresh failure.
- **Local mock external token mode** — simulator generates HS256 external token claims
  (`sub`, `iss`, `aud`, `store_id`, `iat`, `exp`) for `/auth/sessions/exchange` in dev/test.

#### Observability

- **Auth metrics** — added auth request/session/pairing counters and latency histogram:
  `apex_edge_auth_requests_total{operation,outcome}`,
  `apex_edge_auth_request_duration_seconds{operation}`,
  `apex_edge_auth_sessions_total{outcome}`,
  `apex_edge_device_pairings_total{outcome}`.
- **Audit events** — pairing/session lifecycle and auth failure paths are emitted.

#### Quality

- Added endpoint/middleware behaviour tests for auth bootstrap, protection, refresh, and revoke.
- Added simulator tests for strict auth gate and sign-in/sign-out lifecycle.

#### Documentation

- `docs/architecture/README.md` adds auth architecture flow section for pairing, token exchange,
  route protection scope, failure paths, and metrics.

## [0.2.0] — 2026-03-16

Adds synced print-template support with PDF receipt generation and updates release quality gates.

### Added

#### Runtime

- **Synced PDF document generation** — receipt and gift receipt generation now loads synced
  templates (`customer_receipt`, `gift_receipt`) and emits `application/pdf` documents when
  templates are available.
- **Headless-Chrome PDF renderer** — `apex-edge-printing` includes HTML-to-PDF generation
  via `headless_chrome` for document rendering.

#### Storage

- **Print template persistence** — migration `006_print_templates.sql` adds `print_templates`
  table keyed by `(store_id, document_type)`.
- **Template storage APIs** — new storage functions to upsert and fetch print templates.

#### Observability

- **Document render metrics** — `apex_edge_document_render_total{document_type,outcome}`
  and `apex_edge_document_render_duration_seconds{document_type}` added to track render
  outcomes and latency.

#### Quality

- **API behavioural coverage** — tests now validate that finalized receipts and gift receipts
  become valid PDF payloads when synced templates exist.
- **Storage and sync coverage** — tests cover `print_templates` upsert/fetch behavior and
  sync entity application for print templates.

#### Documentation

- `docs/architecture/README.md` adds Section 14 ("Synced PDF Receipt Templates") with
  flow diagram, inputs/outputs, failure paths, and metric references.

### Changed

- Receipt template lookup accepts both `customer_receipt` and legacy `receipt` document types.
- Frontend flow updated to open generated PDFs and attempt browser print for generated documents.

### Fixed

- Unit/pipeline stability adjustments in printing/frontend integration ("Fix unit pipelines").

---

## [0.1.0] — 2026-03-10

Internal alpha release for team-only testing in a controlled environment.

### Added

#### Runtime

- **Outbox dispatcher loop** — `apex_edge_outbox::run_dispatcher_loop` ticks every 30 s
  when `APEX_EDGE_HQ_SUBMIT_URL` is set; resilient to individual dispatch failures.
- **Full sync entity application** — `apex_edge_sync` now persists all core entity types
  received from HQ: `catalog`, `categories`, `price_book` (atomic delete-and-replace),
  `tax_rules`, `customers`, and `promotions`. Unknown entity kinds are debug-logged and
  checkpointed without storage.
- **`Customer` contract type** — `apex-edge-contracts` exposes `Customer` with `id`,
  `code`, `name`, `email`, and `version` fields for use in sync ingest.
- **Configurable CORS** — `build_router` accepts `allowed_origins: Vec<HeaderValue>`.
  Empty list = wildcard (local dev); non-empty = restricted to listed origins.
  Set `APEX_EDGE_ALLOWED_ORIGINS` (comma-separated) at startup to enable restriction.
  Main logs a warning when running in wildcard mode.

#### Storage

- `update_catalog_item_description` — separate function to set description after insert,
  avoiding the Clippy `too_many_arguments` limit on `insert_catalog_item`.
- `replace_price_book_entries` — atomically replaces all price-book rows for a store
  (snapshot sync semantics).
- `insert_customer` now accepts `email: Option<&str>`.

#### Observability

- `OUTBOX_DISPATCHER_CYCLES_TOTAL` counter in `apex-edge-metrics` tracks every
  dispatcher cycle labelled by `outcome` (success / error).
- HTTP route labels in `request_path_to_route` extended to cover all documented routes
  (`/pos/cart/:cart_id`, `/catalog/products`, `/catalog/categories`, `/customers`,
  `/orders/:order_id/documents/gift-receipt`, `/sync/status`).

#### Quality

- **Backend negative-path tests** — metrics endpoint returns 404 when no recorder is
  installed; outbox row moves to DLQ after `MAX_ATTEMPTS`.
- **Dispatcher loop test** — verifies messages are dispatched and the loop is cancellable.
- **Sync entity application tests** — `crates/sync/tests/sync_entity_application_tests.rs`
  covers catalog, categories, price book, tax rules, customers, and invalid-payload
  failure path.
- **CORS tests** — `cors_restricted_trusted_origin_is_allowed` and
  `cors_restricted_unknown_origin_is_rejected` verify both CORS branches.
- **Frontend quality gates** — ESLint (flat config, TypeScript + React Hooks) and Vitest
  (`jsdom` environment) integrated into `frontend/`; `npm run lint` and `npm run test`
  scripts added.
- **CI frontend job** — `.github/workflows/ci.yml` extended with a `frontend` job that
  runs lint and tests on every push.
- **Makefile** — `frontend-lint`, `frontend-test`, `frontend-check` targets added;
  top-level `check` target includes `frontend-check`.

#### Documentation

- `docs/architecture/README.md` updated: Runtime Bootstrap diagram includes CORS
  configuration step and `APEX_EDGE_ALLOWED_ORIGINS`; new Section 11 (Internal Security
  Baseline) diagrams the CORS posture; outbox and sync ingest sections updated to reflect
  dispatcher loop and full entity application.
- `docs/runbook/README.md` — operational runbook for v0.1.0 internal alpha (environment
  variables, startup, health checks, troubleshooting, go/no-go checklist).
- `CHANGELOG.md` — this file.

### Changed

- `insert_catalog_item` reverted to 7-parameter signature (without `description`) to
  satisfy Clippy `too_many_arguments` limit; callers updated.
- All callers of `build_router` updated to pass the new `allowed_origins` argument.
- `SyncError::NotImplemented` removed; unknown entities are now logged and skipped.

### Fixed

- `dispatcher_loop_dispatches_pending_rows_and_can_be_cancelled` test used an
  in-memory SQLite pool with `max_connections(1)` which lost state on future cancellation.
  Fixed by using a named shared in-memory DB (`sqlite:file:{id}?mode=memory&cache=shared`)
  with `max_connections(5)`.
- `metrics_endpoint_returns_404_when_recorder_not_installed` test incorrectly called
  `expect_err()` on an `axum::http::Response` (not a `Result`). Fixed to check
  `response.status()` directly.
- Mock NDJSON sync server served raw bytes for catalog items; updated to serve valid
  `CatalogItem` JSON payloads so `apply_entity_batch` deserialization succeeds in tests.

[Unreleased]: https://github.com/AncientiCe/apex-edge/compare/v2.2.0...HEAD
[2.2.0]: https://github.com/AncientiCe/apex-edge/compare/v2.1.0...v2.2.0
[2.1.0]: https://github.com/AncientiCe/apex-edge/compare/v2.0.0...v2.1.0
[2.0.0]: https://github.com/AncientiCe/apex-edge/compare/v1.2.0...v2.0.0
[1.2.0]: https://github.com/AncientiCe/apex-edge/compare/v1.1.0...v1.2.0
[1.1.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v1.1.0
[1.0.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v1.0.0
[0.7.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v0.7.0
[0.6.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v0.6.0
[0.5.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v0.5.0
[0.4.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v0.4.0
[0.3.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v0.3.0
[0.2.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v0.2.0
[0.1.0]: https://github.com/AncientiCe/apex-edge/releases/tag/v0.1.0
