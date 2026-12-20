# AuthRatio, lending and repayment capture

AuthRatio is a deterministic wallet/token evidence profile derived from committed Evechain records. Core uses it in unsecured borrowing-capacity calculations and as an input to the ordinary token-transfer drain discount. It is not an identity credential, external credit-bureau score or promise of repayment.

## Evidence scope

The event-derived activity and transfer-flow scan uses a rolling 90-day window. For the selected wallet and token, it considers distinct UTC activity days, distinct operation names, independent counterparties and incoming/outgoing token transfers. Wallets controlled by the same owner are not independent counterparties and their transfers do not count as qualifying external flow.

Network participation is derived from authenticated `NODE_HEARTBEAT` events in the 90-day window whose active participant key matches the wallet owner's public key. Settled projection evidence is selected by projection creation time in the same window.

Loan repayment history and default/liquidation status are aggregated from matching loan records and are not separately truncated to 90 days. Early stake exits are summed from the wallet's stake records rather than filtered by the event window. The profile therefore combines several evidence horizons; it is not a pure rolling-90-day credit score.

Incoming flow uses the transfer event's `net_received` when available and falls back to amount otherwise. Outgoing flow uses gross transfer amount. Both are returned, but only incoming flow enters the current borrowing-power formula.

## Score

All terms are integer basis points. The profile starts at 2,500 bps and adds bounded activity, breadth, repayment, projection-success and network-participation terms. Defaults, early exits and projection losses reduce it.

```text
activity_score = min(active_days_90d * 50, 3,000)
breadth_score = min(distinct_operations_90d * 300
                    + external_counterparties_90d * 200, 1,500)
repayment_score = 0 if total_disbursed_value == 0
                  else min(repaid_value * 4,000 / total_disbursed_value, 4,000)
projection_score = min(successful_projection_count * 200, 1,000)
projection_penalty = min(failed_projection_count * 350, 1,750)
participation_score = min(network_participation_days_90d * 20, 1,800)
penalty = default_count * 2,000 + early_unstake_count * 500 + projection_penalty
score_bps = min(saturating(2,500 + activity_score + breadth_score
                           + repayment_score + projection_score
                           + participation_score - penalty), 10,000)
```

`repaid_value` includes recorded repayments and recovered loan-obligation value. A loan counts as a default if it is marked defaulted or liquidated. A settled projection is successful when gain exceeds loss and failed when loss exceeds gain; equal gain and loss add neither count.

## Evidence confidence

Confidence is computed separately:

```text
evidence_count = active_days_90d * 2
               + successful_repayment_count * 5
               + default_count * 5
               + early_unstake_count * 2
               + successful_projection_count * 4
               + failed_projection_count * 4
               + network_participation_days_90d * 3
               + external_counterparties_90d * 2
confidence_bps = min(evidence_count * 250, 10,000)
```

The response exposes the score, confidence and evidence counts. A high score with little evidence is not equivalent to the same score supported by a larger history. Confidence is not a calibrated probability of repayment.

## Borrowing-power calculation

```text
available_balance = max(token_balance - reserved_collateral, 0)
flow_basis = available_balance + incoming_flow_90d / 4
trust_adjusted = floor(flow_basis * score_bps / 10,000)
maximum_unsecured_principal =
  floor(trust_adjusted * confidence_bps / 10,000)
available_unsecured_capacity =
  max(maximum_unsecured_principal - existing_unsecured_exposure, 0)
```

Existing exposure is accumulated from loans for the borrower wallet and token in Created or Active status. A Created loan uses its principal. An Active loan uses disbursed amount less repayments and recovered obligations, plus accrued interest. Locked collateral is deducted from the outstanding amount when calculating unsecured exposure.

When creating a loan, proposed collateral is reserved against the wallet balance before the unsecured portion is checked. The historical incoming-flow component remains separate. Capacity is not an offer, lender-liquidity commitment or reservation.

## Transfer-drain discount

```text
discount_bps = min(floor(score_bps * confidence_bps / 20,000), 5,000)
final_drain_fee = base_drain_fee
                  - floor(base_drain_fee * discount_bps / 10,000)
```

The discount is capped at 50% of the base drain. Low confidence reduces the discount even when the score is high. Protocol settlement transfers bypass the ordinary drain path.

## Automatic incoming-flow capture

When a normal `TransferToken` operation credits a wallet, Core captures 10% of the net amount received for that wallet's Active loans in the same token. Loans are ordered by maturity time; loans without a maturity date sort last; creation time and loan ID break ties. The capture uses the same repayment settlement path as an explicit repayment.

This rule is narrow: it applies to incoming token transfers, not every possible wallet credit. It is separate from loan-obligation propagation, which tracks where value associated with a funded loan has moved. See [Loan obligations](LOAN_OBLIGATIONS.md).

## API

```http
GET /v1/loans/auth-ratio/{wallet_id}/{token_id}
GET /v1/loans/borrowing-power/{wallet_id}/{token_id}
```

The profile route returns score, confidence, evidence counts and flow totals. The borrowing-power route returns available balance, flow, score/confidence, maximum unsecured principal, existing unsecured exposure and remaining capacity. Both are read-only calculations against a committed state snapshot.

## Limits and code references

AuthRatio is a policy heuristic. Ledger evidence can be incomplete, counterparties can behave strategically and historic behavior cannot prove future repayment. AI-based fraud/risk analysis may be advisory off-chain; an opaque model must not set the score, mutate balances or override consensus validation.

The calculated profile is different from the non-transferable `auth_ratio_au` field in TokenVector. Existing lending and obligation-tag logic uses the legacy token asset; ResourceVector dimensions are not eligible for this loan engine.

- `crates/evechain-core/src/loans.rs` — profile, confidence, borrowing power, flow capture, settlement and obligation reconciliation.
- `crates/evechain-core/src/token.rs` — transfer drain and AuthRatio discount.
- `crates/evechain-core/src/transition.rs` — transfer-triggered capture.
- `crates/evechain-core/src/rewards.rs` — versioned fee allocations.
- `crates/evechain-api/src/routes/loans.rs`, `server.rs` — read routes.
