# Node recovery and storage integrity

Evechain reconstructs authoritative state from genesis and certified committed history. The node data directory is not a collection of interchangeable cache files: the event WAL, consensus WAL, commit markers, certified checkpoint and genesis must agree.

Do not manually edit WAL records, remove certificates, copy a checkpoint from another network or replace genesis to make a node start.

## Files that form the recovery record

| File / directory | Role |
|---|---|
| genesis.json | Exact network genesis and commitment |
| events.wal | Append-only serialized LedgerEvent records |
| consensus_commits.wal | Committed proposal records and quorum certificates |
| wal_tx/ | Pending records and committed markers for commit recovery |
| certified.checkpoint.json | Certified state checkpoint associated with a committed proposal |
| state.snapshot.json | Legacy uncertified snapshot format; not trusted by itself |
| forensic_quarantine/ | Interrupted trailing fragments and artifacts quarantined during recovery |
| transactions/programs/index files | Rebuilt/read-optimized metadata, not a substitute for certified history |

The legacy state.snapshot.json without a corresponding certified.checkpoint.json causes recovery to fail closed. It is not accepted as an authoritative checkpoint.

## Startup recovery

StorageDatabase::open_and_recover validates the configured genesis and compares its commitment with the persisted genesis before replay. Recovery then:

1. Inspects pending transaction records and commit markers to determine whether an interrupted write had reached the durable commit boundary.
2. Reads the event and consensus WALs, applying the narrow trailing-fragment recovery rule where permitted.
3. Verifies the event hash chain and strict alignment between events in events.wal and the ordered events embedded in certified consensus proposals.
4. Verifies proposal digests, quorum certificate IDs, network/genesis/protocol commitments, signer-set/consensus-parameter hashes, parent commitments, state roots, event ordering and certificate support.
5. Checks certified checkpoints against the expected genesis and their certified height/root context.
6. Replays the verified committed proposals from genesis or the verified checkpoint to reconstruct the authoritative state.
7. Rebuilds derived transaction/program metadata and entity indexes from the verified result.

The resulting recovery report includes the final height and state root, verified WAL-event count, replayed proposal count, rolled-back uncommitted work and any quarantined artifacts.

## What can be recovered automatically

Only an invalid final fragment that is both unterminated and demonstrably incomplete may be quarantined and truncated back to the last complete newline-terminated record. The same recovery rule applies separately to events.wal and consensus_commits.wal.

Complete but invalid records, corruption in the committed prefix, broken event chains, mismatched WAL contents, invalid certificates, a genesis mismatch or invalid checkpoint fail closed. Do not delete the offending record and restart as a repair method. Preserve the data directory and forensic_quarantine artifacts for investigation.

## Operator procedure

1. Stop the affected node cleanly and prevent concurrent processes from writing to its data directory.
2. Preserve a read-only copy of the complete data directory and relevant logs before attempting repair or resynchronization.
3. Confirm that the configured genesis is the exact network genesis and that the binary/protocol release is compatible with the network.
4. Check disk capacity, filesystem errors, permissions, ownership and whether the storage volume was restored consistently.
5. Restart using the supported node path and inspect the structured recovery report and health/readiness endpoints.
6. If local storage is irrecoverable, use the documented network snapshot/backup and peer catch-up process. Obtain the correct genesis and recovery material from trusted operators; never substitute files from another network.

Do not restore only a checkpoint without the corresponding consensus history/context unless the recovery procedure for the exact release explicitly supports that restore path.

## Integrity checks and monitoring

The storage API provides an explicit full integrity verification method. It checks writable storage, genesis, WAL alignment and checkpoint validity. Do not schedule a full WAL scan on every health probe; the normal health check is intentionally bounded and verifies basic availability rather than re-auditing the entire ledger.

Monitor:
- node health and readiness;
- network height and state root;
- peer connections and synchronization progress;
- signer membership and consensus certificate progression;
- disk space, storage latency and I/O errors;
- backup completion and restore-test results; and
- repeated recovery quarantine, WAL divergence or checkpoint verification errors.

A node that answers /healthz is not necessarily synchronized, participating in consensus or current with the network. Use /readyz, /v1/network/status and /v1/consensus/status and reconcile the reported network ID, height and root with trusted peers/operators.

## Backup discipline

Back up the node data directory and the encrypted node identity with a documented consistency procedure. Protect signer keys and passphrases separately from data backups. Test restores against the exact network genesis and a compatible binary before treating a backup as usable. Keep at least one protected offline recovery copy and restrict access to both the data and the forensic quarantine.
