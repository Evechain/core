import { ClientIdentity, VectorNetworkClient } from "../../sdks/javascript/index.js";

const endpoint = process.env.VNETWORK_ENDPOINT || "http://127.0.0.1:8080";
const networkId = process.env.VNETWORK_NETWORK_ID || "vector-devnet-1";
const vxFile = process.argv[2];

const identity = ClientIdentity.generate("js-sdk-participant");
if (identity.participant_key.public_key_hex === identity.node_key.public_key_hex) {
  throw new Error("Participant and node keys must remain distinct");
}

const client = new VectorNetworkClient(endpoint, identity, networkId);
const info = await client.connect();
console.log("Connected via JS SDK to " + info.network_id + " (height=" + info.height + ")");

const wsEvents = [];
const ws = client.subscribeEvents((evt) => wsEvents.push(evt));

const joinRes = await client.join(["NETWORK"]);
console.log("Joined NETWORK-only participant:", joinRes.participant.participant_id);

const submission = vxFile
  ? await client.submitVxFile(vxFile)
  : await client.submitProgram(
      "js_read_only_acceptance.vx",
      "query network;\nverify proof network;\n",
    );

if (submission.status !== "COMMITTED") {
  throw new Error("Program failed: " + submission.status + " " + submission.error_message);
}
if (!submission.consensus_certificate || !submission.final_state_root || !submission.resulting_event_ids?.length) {
  throw new Error("Committed program is missing its quorum certificate, state root, or event IDs");
}
console.log("Committed JS program " + submission.program_id + " root=" + submission.final_state_root);

const proofs = await client.getLedgerProofs();
if (!proofs.chain_valid) throw new Error("Ledger proof check failed");
ws.close();
console.log("JS SDK workflow succeeded (proofs=" + proofs.event_count + " events, ws=" + wsEvents.length + ")");
