# Loan-obligation tags

Loan-obligation tags track which wallets currently hold token value associated with an outstanding loan. The tag lets a portion of loan exposure follow transferred value rather than remaining permanently attributed to the original borrower wallet.

A tag is protocol accounting metadata. It does not convert a token into another asset, create a legal lien or authorise an arbitrary debit. Recovery is limited to tagged value and the holder's available token balance.

## Lifecycle

A tag is keyed by loan ID and records the loan token, borrower wallet, total outstanding tagged amount, per-wallet holdings, due time, status, creation time and version.

When a loan's disbursed amount or accrued interest increases, Core calculates the positive delta and adds it to the tag's outstanding amount and the borrower's holding. This follows funding/draw and interest accrual; an unfunded loan proposal alone does not create a funded obligation tag.

Repayment reduces the tag by the repayment delta. Core releases the borrower's holding first, then other holders in lexicographic wallet-ID order. When the outstanding tag reaches zero, its status becomes `REPAID` and the holdings are cleared. Recovered amounts are also included in loan settlement accounting.

## Propagation during transfers

After an ordinary token transfer is calculated, Core propagates active tags for the same token held by the sender. The deterministic propagation path:

1. Builds a recipient map from the destination wallet's net received amount.
2. Adds the transfer's recorded drain-reward allocations, including reserve and other reward wallets.
3. Checks that total delivered amount does not exceed the gross transfer amount.
4. For each eligible tag, caps gross tagged amount by both the sender's holding and gross transfer amount.
5. Calculates delivered tagged value in proportion to total delivered value.
6. Distributes that tagged value among destination/reward wallets in proportion to their credited amounts. Canonical wallet ordering and a final remainder rule make rounding deterministic.
7. Reduces the sender's holding and adds allocated shares to recipient holdings. The loan's total outstanding exposure is not reduced by transfer.

Eligible obligations are sorted by due time, with no due time last and loan ID as a tie-breaker. The result is stored with the transfer event and checked during replay.

A transfer can therefore propagate a tag to the recipient and to wallets paid from the transfer drain. The protocol tracks the location of value for recovery; it does not make each recipient a party to the original loan agreement.

## Repayment and recovery

An explicit repayment follows the normal loan settlement path. The repayment delta releases tagged exposure, starting with the borrower and then other holders in stable order. Automatic incoming-flow capture also uses the same loan repayment path.

After an active loan has been explicitly marked defaulted, the lender may submit `ExecuteLoan` with action `recover`. The lender wallet must authorise `LoanInteract`. Core attempts to recover tagged tokens from current holders, prioritising the borrower and then sorting other wallet IDs. Recovery is capped by the outstanding tag, the holder's tag amount and the holder's actual available token balance.

Recovered value moves to the lender wallet through protocol settlement. The holder's tag is reduced and `obligations_recovered` on the loan is advanced. If the entire remaining tag is recovered, the tag becomes `RECOVERED`; partial recovery leaves the remaining exposure outstanding. The loan transitions to Repaid when repayments plus recovered amounts settle the total amount owed.

Recovery does not sweep untagged funds to make up a shortfall. If tagged value has been spent or the holder no longer has enough tokens, the recovery may be partial.

## Relationship to AuthRatio

The deterministic AuthRatio profile includes repayments and recovered obligation value in its repayment evidence. A recovery updates the loan's settled accounting; a default remains a separate negative signal. See [AuthRatio and credit](AUTHRATIO_AND_CREDIT.md).

## Read API

```http
GET /v1/economy/loan-obligations
```

The response contains current obligation-tag records and a count. The route is read-only. Loan creation, funding, draw, repayment, default and recovery remain signed `CreateLoan`/`ExecuteLoan` operations submitted through the loan or general transaction endpoint.

## Invariants and limitations

- The tag's token and borrower remain bound to the corresponding loan.
- Disbursement and accrued-interest deltas increase tagged exposure; repayment and recovery reduce it.
- A token transfer moves tag attribution but does not settle the debt.
- Replay must reproduce the same tag distribution and recovery result.
- Recovery requires explicit default and lender `LoanInteract` authority.
- Only tagged balances and actual available token balances are recoverable through this path.
- The loan and obligation engine is based on the legacy token asset; ResourceVector dimensions are not eligible.
- A tag is not a legal lien, guarantee or substitute for external credit enforcement.

## Code references

- `crates/evechain-types/src/economy.rs` — obligation tag and transfer types.
- `crates/evechain-core/src/loans.rs` — reconciliation, transfer propagation and recovery.
- `crates/evechain-core/src/transition.rs` and `replay.rs` — dispatch and replay verification.
- `crates/evechain-core/src/state.rs` — state registry and canonical commitment.
- `crates/evechain-api/src/routes/economy.rs` — read route.
