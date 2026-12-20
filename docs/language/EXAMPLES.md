# Vector Language examples

The repository's runnable source programs and declarative modules are under examples/vector-language/. Compile/check them with the eve CLI from a build that matches the language/compiler version used by the target network.

| File | Kind | Purpose |
|---|---|---|
| policies.vdx | Module | Reusable policy and Token declarations |
| shared-wallet.vdx | Module | Reusable Space, Region and Wallet declarations |
| connect.vx | Program | Network target/compatibility check |
| participant-join.vx | Program | Participant-scope check |
| create-space.vx | Program | Create a Space |
| create-region.vx | Program | Create a Space and Region hierarchy |
| create-wallet.vx | Program | Create hierarchy and Wallet key binding |
| create-token.vx | Program | Create a three-dimensional Token |
| transfer-token.vx | Program | Transfer Token dimension 0 under drain policy |
| create-contract.vx | Program | Create a vContract |
| execute-contract.vx | Program | Create and execute a vContract |
| create-loan.vx | Program | Create and exercise a vLoan lifecycle |
| query-network.vx | Program | Query network state/output |
| reconstruct-entity.vx | Program | Reconstruct an entity from event history |
| bootstrap-atlas.vx | Program | Development-profile ATLAS bootstrap fixture |
| complete-network-workflow.vx | Program | End-to-end program with pinned .vdx imports |

Example local validation:

```sh
eve language check examples/vector-language/complete-network-workflow.vx
eve language compile examples/vector-language/complete-network-workflow.vx
```

Compilation alone does not submit or commit the program. Submission requires a signed participant request; signers independently compile and execute the same source bundle. Some examples create objects and therefore require matching network scope, genesis policy and prior state.
