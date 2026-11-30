# Canonical Network Vocabulary

Vector Network uses the following names consistently across protocol types, APIs, configuration, SDKs, operator tooling, deployment resources, tests, and documentation.

| Canonical term | Meaning |
|---|---|
| **Sandbox** | Local and development network profile |
| **Beta** | Public or shared pre-release network profile |
| **Live** | The permanent public network profile |
| **Support** | A cryptographically signed consensus response by a network signer |
| **Signer** | A network participant authorized by the active signer set to propose and support state transitions |

## Protocol compatibility

The vocabulary migration changes serialized consensus type names, JSON field names, configuration keys, and signing-domain labels. The protocol identifier is therefore `vector-network/2.0.0`.

Do not mix version 1 and version 2 nodes or SDKs in the same consensus network. Provision every node from the same Live/Beta/Sandbox genesis format, upgrade all signers together, and verify the shared genesis commitment before reconnecting peers.

## Operating principles

- Sandbox, Beta, and Live profiles retain their separate safety policies.
- Live networks require shared genesis, independently operated signers, protected signing keys, and a configured transfer policy.
- A Support is accepted only after its signature and complete proposal binding have been verified.
- A signer must persist its signing intent before returning a signed Support.
