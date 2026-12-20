# AuthRatio, lending and flow capture

AuthRatio is a deterministic trust signal derived from Evechain ledger evidence. In the current implementation it is calculated for a wallet/token pair and is used by the loan engine and transfer-fee policy.

It is not a conventional identity score, an external credit-bureau score or a guarantee that a borrower will repay. The result is a bounded protocol calculation over the history available to the network.

## Inputs and evidence window

The event-derived activity and transfer-flow inputs use a rolling 90-day window. For the selected wallet and token, the calculation considers:

- distinct UTC days with qualifying activity;
- distinct operation names, rather than the raw count of every operation;
- distinct external wallet counterparties;
- incoming net token flow from independently owned wallets;
- outgoing token flow to independently owned wallets;
- repayment records and default/liquidation status for matching loans with an external lender.

Transfers between wallets controlled by the same owner do not count as independent counterparties or qualifying external flow. Loan evidence is also filtered to exclude loans where the lender and borrower wallets have the same owner.

The 90-day window applies to the event-derived activity and flow scan. Repayment counts and repayment totals are aggregated from the matching loan records' repayment history; they are not separately truncated to 90 days in the current implementation.

Incoming flow is measured using the transfer's net received amount where that field is available. Outgoing flow uses the transfer amount. The two values are returned for visibility, but only incoming flow currently contributes to the borrowing-capacity formula.

## Score and confidence

All values are expressed in basis points, where 10,000 represents 100%.

The current score is assembled from four terms:

```text
activity_score  = min(active_days_90d × 50, 3,000)

breadth_score   = min(
  distinct_operations_90d × 300
  + external_counterparties_90d × 200,
  1,500
)

repayment_score = 0, if total_disbursed_value = 0
                  min(repaid_value × 4,000 / total_disbursed_value, 4,000)
                  otherwise

default_penalty = default_count × 2,000

score_bps = min(
  max(2,500 + activity_score + breadth_score
      + repayment_score - default_penalty, 0),
  10,000
)
```

The evidence-confidence value is calculated separately:

```text
evidence_count = 2 × active_days_90d
               + 5 × successful_repayment_count
               + 5 × default_count
               + 2 × external_counterparties_90d

confidence_bps = min(evidence_count × 250, 10,000)
```

The score expresses the direction and strength of the available evidence under this policy. Confidence expresses how much qualifying evidence exists. A high score with little evidence is therefore not treated the same as a high score supported by a deeper history.

These are the current protocol weights, not universal credit-scoring constants. Changing them changes consensus-visible economic behaviour and must be handled as a protocol change.

## Borrowing-power calculation

The borrowing-power assessment is calculated for one wallet and one token. In simplified form, the current implementation applies the following sequence:

```text
available_balance = max(wallet_token_balance - reserved_collateral, 0)

flow_basis = available_balance + incoming_flow_90d / 4

trust_adjusted = flow_basis × auth_ratio_bps / 10,000

maximum_unsecured_principal =
  trust_adjusted × auth_confidence_bps / 10,000

available_unsecured_capacity =
  max(maximum_unsecured_principal - existing_unsecured_exposure, 0)
```

The implementation uses checked integer arithmetic and integer division at each step. It does not use floating-point calculations.

Existing unsecured exposure is accumulated from loans for the same borrower wallet and token in Created or Active status. For a Created loan, the principal is used as the outstanding amount; for an Active loan, the disbursed amount less repayments is used. Locked collateral is subtracted from each loan's outstanding amount when calculating unsecured exposure.

When a loan is created, the proposed collateral amount is passed as reserved balance and deducted from the available-balance component. The 90-day incoming-flow measure remains a separate historical input to the formula. Outgoing flow is reported in the response but is not currently part of the capacity formula.

The amount returned is a ceiling on the borrower's calculated unsecured capacity under the current policy. It is not a guarantee that a lender has sufficient liquid funds, that a loan will be approved under every other validation rule, or that the borrower can repay in future conditions.

## Automatic repayment from incoming transfers

When a normal `TransferToken` operation credits a wallet, the transition checks for Active loans held by that wallet in the same token.

The capture is 10% of the net amount received after the transfer drain. That amount is applied to eligible loans in ascending maturity order; loans without a maturity date sort after dated loans, with creation time and loan ID used as tie-breakers. The engine then uses the same loan repayment settlement path used by an explicit repayment.

This behaviour is deliberately narrower than “capture every incoming balance change”:

- It is triggered by a wallet-to-wallet `TransferToken` operation.
- It applies only to Active loans in the received token.
- It does not capture value credited by every other possible operation.
- It does not implement a transferable obligation that follows token units into later wallets.

The repayment and transfer events are recorded through the normal ledger transition, rather than through an off-ledger collector.

## AuthRatio and transfer drain

The configured drain is first derived from the transfer's hierarchy scope. The sender's AuthRatio profile is then used to calculate a fee discount:

```text
discount_bps = min(
  floor(score_bps × confidence_bps / 20,000),
  5,000
)

discount_amount = floor(base_drain_fee × discount_bps / 10,000)
final_drain_fee = base_drain_fee - discount_amount
```

The discount is capped at 50% of the base drain. Low evidence confidence reduces the discount even when the score is high. Protocol settlement transfers bypass the ordinary transfer drain and this discount path.

The remaining transfer fee is redistributed under resource reward policy version 1. The configured role allocations are 20% to eligible node hosts, 15% to the token creator, 25% to wallet creators, 25% to region creators and 5% to space creators. These role shares total 90%; the protected reserve share, ineligible allocations and integer-rounding remainder stay with the network reserve.

This is the current transfer-fee allocation mechanism. It is not yet a staking-reward distribution system and does not implement the proposed lending-interest, projection-profit, inflation or insurance-premium reward streams.

## Determinism, AI and limits

AuthRatio is computed from committed records using fixed integer arithmetic. That makes the result reproducible by every validating node and inspectable from its inputs. An opaque AI model must not set balances, override the score, approve borrowing or influence consensus.

An off-chain model may help an operator or application identify anomalies or recommend policy changes, but its output is advisory. Any change to consensus-critical scoring rules must be explicit, versioned and deterministic.

Determinism does not mean the score can never be wrong. Ledger evidence can be incomplete, counterparties can behave strategically, and a heuristic cannot predict every future repayment failure. The score should be presented with its confidence and input history, not as a claim of certainty.

## API

The current HTTP API exposes a read-only assessment:

```http
GET /v1/loans/borrowing-power/{wallet_id}/{token_id}
```

The response is a `BorrowingPower` object containing the wallet and token IDs, available balance, incoming and outgoing 90-day flow, AuthRatio score and confidence, maximum unsecured principal, existing unsecured exposure, available unsecured capacity and calculation timestamp.

There is no separate public AuthRatio-profile endpoint in this API version. Creating or executing a loan remains a signed `NetworkOperation` submitted through the loan endpoint or the generic transaction interface.

## Code references

- `crates/evechain-core/src/loans.rs` — score, confidence, borrowing-power, flow-capture and loan settlement logic.
- `crates/evechain-core/src/transition.rs` — transfer-triggered repayment hook.
- `crates/evechain-core/src/token.rs` — transfer drain discount and fee event.
- `crates/evechain-core/src/rewards.rs` — versioned transfer-fee allocations.
- `crates/evechain-types/src/entity.rs` — AuthRatioProfile and BorrowingPower response structures.
- `crates/evechain-api/src/routes/loans.rs` — borrowing-power read route.
