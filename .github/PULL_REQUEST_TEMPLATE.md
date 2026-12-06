## Summary

Describe the problem and the change in implementation terms.

## Design and compatibility

- What behavior or interface changes?
- Does this affect protocol types, canonical encoding, consensus, storage, replay, SDKs, CLI or deployment?
- Is any migration or coordinated rollout required?

## Verification

List the exact commands and GitHub Actions checks run. Distinguish tests that passed from checks that were not run.

## Security and operations

Describe key-handling, authorization, network exposure, data migration and operational implications where relevant.

## Review checklist

- [ ] The change is scoped and based on current main.
- [ ] Regression tests cover the changed behavior.
- [ ] Formatting, linting and relevant cross-language checks pass.
- [ ] Documentation and examples match the implementation.
- [ ] No secrets or generated deployment material are included.
- [ ] No required CI check was weakened, disabled or bypassed.
