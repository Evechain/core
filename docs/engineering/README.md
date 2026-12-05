# Engineering Records

This directory retains engineering records produced during implementation and verification work: design decisions, audits, defect registers, security reviews, repair notes, test strategies, storage/consensus invariants and acceptance reports.

They are useful for understanding why a change was made and what a particular review examined at that time. They are not all maintained as live operational documentation.

## How to interpret these files

- Treat an audit, repair register or acceptance report as a record of the source revision and scope it describes.
- Do not infer current repository state from a filename containing “FINAL”, “COMPLETE” or “ACCEPTANCE”.
- A historical test result is not evidence that the same test passes on the current branch.
- A remediation note is not proof that all related risks have been eliminated.
- A planned roadmap item is not an implemented feature.

For current component responsibilities, read the [Architecture Guide](../../ARCHITECTURE.md). For current build and test requirements, read [Contributing](../../CONTRIBUTING.md) and the CI workflow at .github/workflows/ci.yml. For current deployment procedures, use the focused runbooks under docs/operations/.

When a historical document conflicts with current source code, current tests or the active CI workflow, the source and its current verification are authoritative. Preserve historical reports for traceability; update the active guide when an operational procedure changes.
