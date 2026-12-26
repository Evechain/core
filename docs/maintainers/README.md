# Maintainer guide

This directory contains current repository-maintenance guidance, not end-user installation instructions.

## Change review
- Use [Contributing](../../CONTRIBUTING.md) for required tests, compatibility review and pull-request expectations.
- Use [Security](../../SECURITY.md) for vulnerability handling and key-custody boundaries.
- Check the actual workflow runs on the exact commit under review. A formatter or source-analysis success does not substitute for Rust builds, tests, Clippy or SDK package validation.
- Keep protocol issues open until their acceptance tests pass. Mark partially implemented behavior as partial and record remaining requirements.

## Releases
Use [SDK package release instructions](../sdk/RELEASING.md) and the checked-in workflows under `.github/workflows/`. Do not publish from a feature branch. Registry releases must be cut from a reviewed immutable tag.

## Historical records
The previous branch-specific acceptance and audit snapshots were removed during the documentation reorganization. Use Git history for their exact contents; do not infer current project status from old reports. The [history index](history/README.md) explains this boundary.
