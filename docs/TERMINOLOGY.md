# Evechain Protocol Vocabulary

Evechain uses the following protocol names consistently across protocol types, APIs, configuration, SDKs, operator tooling, deployment resources, tests, and documentation.

| Canonical term | Meaning |
|---|---|
| **Sandbox** | Local and development network profile |
| **Beta** | Public or shared pre-release network profile |
| **Live** | The permanent public network profile |
| **Support** | A cryptographically signed consensus response by a network signer |
| **Signer** | A network participant authorized by the active signer set to propose and support state transitions |
| **Person** | A human principal linked to a participant identity; distinct from node and agent keys |
| **Entity** | An independently owned or controlled subject such as a personal workspace, organisation or project |
| **Agent** | A separately keyed machine principal that acts only under scoped capabilities |
| **Capability** | A signed, scoped READ, WRITE, OWN or ACT authorization with limits, expiry and delegation rules |

## Protocol compatibility

The vocabulary migration changes serialized consensus type names, JSON field names, configuration keys, and signing-domain labels. The protocol identifier remains `vector-network/2.1.0`. The Evechain public-brand migration does not change serialized protocol identifiers, environment variable names, signing domains, or network genesis commitments.

Do not mix version 1 and version 2 nodes or SDKs in the same consensus network. Provision every node from the same Live/Beta/Sandbox genesis format, upgrade all signers together, and verify the shared genesis commitment before reconnecting peers.

## Web4 rights

- **READ** authorizes inspection of a permitted resource.
- **WRITE** authorizes permitted non-financial state or metadata changes.
- **OWN** authorizes ownership and lifecycle management within delegated authority.
- **ACT** authorizes explicitly permitted operations under their constraints.

These rights are independent. OWN does not imply ACT, and a pending-key agent cannot act.

## Economic vocabulary

| Canonical term | Meaning |
|---|---|
| **TokenVector** | The fixed three-component wallet balance representation: transferable token amount, non-transferable AuthRatio units, and non-transferable energy. |
| **ResourceVector** | A sparse map of resource-dimension IDs to integer amounts. Its schema is extensible; the current branch does not yet execute the full resource-economy action set. |
| **ResourceDimension** | Metadata for a named resource, including its kind, issuer, supply limits and transferability policy. |
| **AuthRatio** | A deterministic wallet/token trust score derived from ledger activity and loan evidence. The current score is expressed in basis points and is separate from the TokenVector's AuthRatio-unit component. |
| **AuthRatio confidence** | A separate evidence-coverage measure. It scales the effect of the score in borrowing-power and drain-discount calculations. |
| **Vector flow** | Token transfer activity measured from qualifying external counterparties over the current 90-day evidence window. |
| **Flow capture** | The current loan transition's capture of 10% of net incoming TransferToken value for repayment of the receiving wallet's active loans in that token. |
| **Drain** | A hierarchy-scoped transfer fee. Under the current policy it is redistributed to eligible network/resource participants and the network reserve, rather than treated as an automatic burn. |
| **DeEco** | Evechain's on-ledger local-economy model for price observations, production, trade, market state, policy limits and derived macroeconomic reports. |
| **Token transport** | A cross-network movement protocol primitive requiring origin and destination quorum certificates. The current branch has intent/certificate verification and P2P envelopes, but not a complete escrow-to-mint workflow. |

## Operating principles

- Sandbox, Beta, and Live profiles retain their separate safety policies.
- Live networks require shared genesis, independently operated signers, protected signing keys, and a configured transfer policy.
- A Support is accepted only after its signature and complete proposal binding have been verified.
- A signer must persist its signing intent before returning a signed Support.
