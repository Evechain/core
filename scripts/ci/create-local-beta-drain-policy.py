#!/usr/bin/env python3
"""Create only the explicit zero-fee drain policy required by the disposable CI lab."""

import json
import os
from pathlib import Path

runner_temp = os.environ.get("RUNNER_TEMP")
if not runner_temp:
    raise SystemExit("RUNNER_TEMP is required")

policy = {
    "policy_version": 1,
    "same_wallet": {"status": "CONFIGURED_BPS", "bps": 0},
    "different_wallets_same_region": {"status": "CONFIGURED_BPS", "bps": 0},
    "different_regions_same_space": {"status": "CONFIGURED_BPS", "bps": 0},
    "different_spaces": {"status": "CONFIGURED_BPS", "bps": 0},
}
target = Path(runner_temp) / "ci-drain-policy.json"
target.write_text(json.dumps(policy, indent=2) + "\n", encoding="utf-8")
