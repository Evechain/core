# Economic action lifecycle

This document defines the authorization and accounting path for economic actions on PR #23.

## Security boundary

A signed network request authenticates the actor and binds the operation payload. Consensus validators re-execute that operation against the same pre-state before supporting a proposal. A validator signature or quorum certificate proves network approval of the deterministic state transition; it does **not** replace the source wallet's economic consent.

Every user-originated debit must therefore pass wallet authorization at the economic boundary. A reducer must never infer debit authority solely from the actor being an enrolled participant, proposer, validator, contract caller, Web4 Agent, or transport peer.

The same all-asset conservation guard runs after the staged economic reducer and during vector-economy event replay. Direct reducer callers use the guarded public economic-action entry point; they do not bypass the network commit boundary's checks.

## Required lifecycle

1. **Authenticate and bind the operation.** Validate the signed request envelope, network, nonce, request ID, actor scope and canonical operation payload. Validators independently re-run the operation from the committed pre-state.
2. **Resolve the actual source wallet and asset.** Use a wallet ID and an explicit `EconomicAsset` (Token or Resource). Token IDs identify assets; wallets identify holders.
3. **Authorize the wallet action.** Use `verify_wallet_permission` for wallet-scoped authorization and `verify_asset_permission` for asset-scoped actions. They check the wallet key's permission, revocation and expiry, token scope where applicable, and per-operation amount. Economic actions without a wallet-cosignature payload must reject wallets whose approval threshold is greater than one for `Send`, `Drain`, `LoanInteract` or economic `ManageKeys` operations. Privileged wallet-key administration outside economic state transitions remains separately tracked in issue #27.
4. **Handle threshold-capable token transfers explicitly.** Token-vector transfers use the vector-specific permission checker and canonical cosignature payload. All four coordinates—Token, Compute, Energy and AuthRatio—must be bound. Any additional resource charge is separately authorized; it cannot inherit multisig approval unless that charge is part of the signed approval payload.
5. **Authorize the destination.** Apply the wallet receive policy before crediting a destination wallet. An escrow release may use the consent already committed when the funds were placed in escrow, provided the beneficiary and release conditions are fixed and validated.
6. **Move value through the shared asset mover.** Use `move_asset` for Token and Resource movements where the operation is a direct economic move. Loan and contract escrow compatibility helpers delegate to this implementation; they must not maintain a second debit/credit algorithm. Shared movement is staged and commits only after debit, credit and supply checks succeed. Token creation, dimension adjustment, loan creation/execution and contract execution also stage their full state/event transition before commit.
7. **Commit a deterministic transition.** Checked arithmetic, supply checks, state updates and the operation event must agree. Failed operations must not be committed. Consensus replay must derive the same events and state root.

## Action-family rules

- **Token transfers:** `apply_transfer_token` and `apply_transfer_token_vector` are the threshold-capable path. Their actor and cosigners must pass wallet permission checks; the signed approval bytes bind the destination, network, protocol, token and amounts.
- **Resource transfers, consumption, market orders, staking, rewards, projections and insurance:** use the shared asset authorization guard for source-wallet debits. If the action type cannot carry wallet cosignatures, multisig wallets fail closed rather than silently falling back to single-key authorization.
- **Loans:** borrower acceptance, lender funding/draw, borrower repayment and lender-controlled loan transitions use the same wallet/asset guard. Protocol settlement is not an authorization bypass.
- **Contracts:** escrow deposits require both contract interaction authority and the shared wallet Send authorization. Contract escrow movement uses the shared asset mover. A metered execution includes `compute_payer_wallet_id` in its signed argument object; the protocol removes that reserved field before contract action semantics are evaluated.
- **Web4 and Agent execution:** Web4 entity actions include `compute_payer_wallet_id` in the signed argument map when Compute is registered. The reserved field is excluded from the entity action's business arguments. The reducer checks that exact wallet's Send permission and balance; it never searches for a convenient payer. A Web4 capability alone does not grant wallet spending authority.
- **Issuance and rewards:** resource/token issuance and token-dimension increases validate the destination receive policy. Fee/reward recipients are filtered by their current receive policy; unallocated shares remain in the reserve rather than being forced into Frozen or sender-restricted wallets.
- **Pre-funded escrow settlement:** a reducer may release already-locked value to the committed owner/beneficiary under the original mandate; it must not treat the escrow as an arbitrary wallet debit.

## Wallet reputation and public reads

`GET /v1/wallets/:wallet_id`, `GET /v1/wallets/:wallet_id/vector` and
`GET /v1/wallets/:wallet_id/reputation` are public ledger-read endpoints.
They expose committed public wallet metadata, balances, market valuation and
the versioned reputation calculation; they do not imply that a caller has
`VIEW` authority over private application data. A public-chain balance is
not confidential merely because a Wallet also has a `VIEW` permission.

The `VIEW` permission is an authorization capability for private wallet-scoped
application data. Any future endpoint that returns private metadata, identity
attributes, off-chain documents or non-public policy material must require a
signed read request and verify `WalletPermission::View` against the exact
wallet and resource. A private read must never be implemented by extending the
public wallet response. Public wallet serialization must not include private
keys, signing material or proof-of-possession secrets.

The reputation endpoint returns `WalletReputationSnapshot`, with a policy
version, integer 0–100 score, confidence, basis-point score and component
breakdown. The wallet score uses the minimum per-token profile so adding a
token cannot improve trust; confidence is averaged only over profiles with
evidence. Empty history is a neutral score with zero confidence, not proof of
good behavior. Inbound transfers are recorded as flow but cannot create
positive reputation activity or counterparty breadth. Token/resource transfer
activity below the configured base-value notional floor is not reputation
evidence. Evidence-backed stake slashes contribute a time-decaying security
penalty. AuthRatio issuance remains a separate evidence-earned calculation;
the reputation baseline is not itself an issuance grant.

## Explicit boundaries tracked elsewhere

- Resource-specific delegated allowlists and the full wallet authorization schema are tracked in issue #27.
- A single canonical wallet balance representation and full escrow/supply accounting audit are tracked in issue #26.
- Web4 identity/capability unification is tracked in issue #32.
- Protocol-version activation, bridge transport and complete gossip lifecycle are tracked in issues #31, #34 and #35.

Any new economic action must follow this lifecycle and add unauthorized, threshold, amount-boundary, replay and conservation tests before it is considered complete.

## Projection payout consent and evidence

A projection that may pay gains from a second wallet must carry a
`ProjectionPayoutMandate` signed by the payout wallet's authorized Send keys. The canonical mandate domain v2 binds the funding/source wallet as well as the payout and destination wallets.
The canonical signing payload is domain-separated and binds the network and
protocol versions, projection ID, source/funding wallet, beneficiary wallet, payout wallet, asset,
principal, maximum gain, maximum loss basis points, settlement start, expiry
and one-time nonce. The mandate's approvals must meet the payout wallet's
configured approval threshold, and each signer must still have the required
Send permission and amount limit when the projection is created.

The reducer stores the verified mandate with the projection. Settlement cannot
change its beneficiary, asset or payout wallet, cannot occur before the signed
settlement time or after mandate expiry, and cannot debit more than the signed
maximum gain. The projection's escrow principal is released through the common
asset mover; any gain is debited from the committed payout wallet only after
checking the beneficiary's receive policy. A settled projection cannot settle
again.

Every v2.2 settlement commits an evidence reference and a canonical 32-byte
BLAKE3 digest, and also carries fresh signatures from the payout wallet over
the exact gain, loss, outcome tag, evidence reference and digest. These
signatures are verified against the payout wallet's current Send permissions,
per-operation amount limits and approval threshold at settlement time. A
network signer therefore cannot unilaterally choose a payout result and debit
the payout wallet using only the previously authorized maximum exposure.
These are bilateral counterparty approvals, not an oracle proof: the digest
makes an evidence package tamper-evident but cannot establish the truth of
arbitrary off-chain data. A production oracle integration still needs its own
trusted provider registry, proof format and consensus verification path.

## Metered execution payer

When a network registers the Compute dimension, every contract execution and Web4 entity action must identify its Compute payer in the signed operation payload using the reserved key `compute_payer_wallet_id`. The value is a wallet ID, not an actor ID or token ID.

The deterministic reducer:
- rejects a missing, blank or unknown payer when Compute is active;
- verifies `Send` authority and the exact amount against that wallet and the active protocol state;
- debits only that wallet through the shared resource-consumption path;
- records the payer in the event so replay can consume from the same wallet; and
- rejects a replay whose signed argument payer and recorded payer disagree.

A node's consensus role, an Agent's entity capability and the ordering of wallet IDs are never grounds to pick a payer. If the Compute dimension is not registered, execution is unmetered for compatibility and a payer field is not accepted.
