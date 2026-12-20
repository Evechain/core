# Support

Please keep support conversations respectful and follow the [Code of Conduct](CODE_OF_CONDUCT.md).

Use the channel that matches the kind of report.

| Need | Where to go |
|---|---|
| Usage questions, SDK integration and design discussion | [GitHub Discussions](https://github.com/Evechain/core/discussions) |
| Reproducible defects and actionable feature requests | [GitHub Issues](https://github.com/Evechain/core/issues) |
| Security vulnerabilities | [Private vulnerability reporting](https://github.com/Evechain/core/security/advisories/new) |

## Reporting a defect

Include the affected release or commit, operating system, language/runtime and toolchain versions, expected behavior, observed behavior, exact command or API request, and a minimal reproduction. For a network issue, include the profile, network ID, protocol version, endpoint type, node height and relevant request/transaction identifiers.

Provide logs limited to the failing component and time window. Redact authorization headers, API/admin tokens, private keys, key envelopes, passphrases, signed personal data, private genesis material and any other credential or sensitive user information before sharing.

An HTTP success response does not necessarily mean a transaction has reached consensus finality. When reporting an uncertain write, include the transaction or program status and whether a certificate/state root was returned. Check status before retrying the operation with a new request.

## Security reports

Do not report exploitable vulnerabilities in public issues or discussions. Follow [SECURITY.md](SECURITY.md) and use the private reporting channel. Do not attach secrets or production key material to a public report.
