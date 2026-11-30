package main

import (
	"encoding/json"
	"fmt"
	"log"
	"strings"

	vnetwork "github.com/vnetworkx/vnetwork-sdk-go"
)

func main() {
	const seedHex = "1111111111111111111111111111111111111111111111111111111111111111"
	const nodeSeedHex = "2222222222222222222222222222222222222222222222222222222222222222"
	id, err := vnetwork.IdentityFromKeys("parity", seedHex, nodeSeedHex)
	if err != nil {
		log.Fatal(err)
	}
	multiChunk := strings.Repeat("vector-network-", 200)
	canon, err := vnetwork.CanonicalJSONBytes(map[string]any{
		"b":    2,
		"nil":  nil,
		"html": "<a>&",
		"a": map[string]any{
			"z": true,
			"m": []int{3, 1, 2},
		},
	})
	if err != nil {
		log.Fatal(err)
	}
	sig, err := id.ParticipantKey.Sign(canon)
	if err != nil {
		log.Fatal(err)
	}
	ok, err := vnetwork.VerifyEd25519(id.ParticipantKey.PublicKeyHex, canon, sig)
	if err != nil || !ok {
		log.Fatalf("Go Ed25519 self-verify failed: %v", err)
	}

	submitCanon, err := vnetwork.CanonicalJSONBytes(vnetwork.CanonicalProgramSubmitMap(
		id.ParticipantKey.PublicKeyHex,
		"bootstrap-atlas.vx",
		"Wallet Main;",
		map[string]string{"policies.vdx": "Space ATLAS;"},
		"vector-devnet-1",
		"req_0001",
		7,
		map[string]any{"dry": false},
	))
	if err != nil {
		log.Fatal(err)
	}
	submitSig, err := id.ParticipantKey.Sign(submitCanon)
	if err != nil {
		log.Fatal(err)
	}

	popCanon, err := vnetwork.CanonicalJSONBytes(vnetwork.CanonicalWalletPoPMap(
		"vector-devnet-1",
		"wal_demo",
		id.ParticipantID,
		id.NodeKey.PublicKeyHex,
		"wallet_key_authorization",
		"pop_1",
		nil,
	))
	if err != nil {
		log.Fatal(err)
	}
	popSig, err := id.NodeKey.Sign(popCanon)
	if err != nil {
		log.Fatal(err)
	}

	xferCanon, err := vnetwork.CanonicalJSONBytes(vnetwork.CanonicalTransferApprovalMap(
		"vector-devnet-1",
		"tok_atlas",
		"wal_a",
		"wal_b",
		"250",
	))
	if err != nil {
		log.Fatal(err)
	}
	xferSig, err := id.ParticipantKey.Sign(xferCanon)
	if err != nil {
		log.Fatal(err)
	}

	web4Canon, err := vnetwork.CanonicalJSONBytes(map[string]any{
		"op": "CreateEntity",
		"payload": map[string]any{
			"entity_id": "ent_parity",
			"entity_type": "ORGANIZATION",
			"name": "Parity Entity",
			"parent_entity_id": nil,
			"metadata": map[string]string{"department": "protocol", "purpose": "parity"},
		},
	})
	if err != nil {
		log.Fatal(err)
	}
	web4Sig, err := id.ParticipantKey.Sign(web4Canon)
	if err != nil {
		log.Fatal(err)
	}

	agentPopCanon, err := vnetwork.CanonicalJSONBytes(vnetwork.CanonicalAgentKeyEnrollmentObject(
		"vector-devnet-1",
		"agt_parity",
		id.NodeKey.PublicKeyHex,
		1,
		"agent-pop-1",
	))
	if err != nil {
		log.Fatal(err)
	}
	agentPopSig, err := id.NodeKey.Sign(agentPopCanon)
	if err != nil {
		log.Fatal(err)
	}

	web4ReadCanon, err := vnetwork.CanonicalJSONBytes(vnetwork.CanonicalWeb4ReadObject(
		"vector-devnet-1",
		id.ParticipantKey.PublicKeyHex,
		map[string]string{"resource_kind": "ENTITY", "resource_id": "ent_parity"},
		123456,
	))
	if err != nil {
		log.Fatal(err)
	}
	web4ReadSig, err := id.ParticipantKey.Sign(web4ReadCanon)
	if err != nil {
		log.Fatal(err)
	}

	out, _ := json.Marshal(map[string]any{
		"lang":               "go",
		"empty_b3":           vnetwork.Blake3Hex([]byte("")),
		"hello_b3":           vnetwork.Blake3Hex([]byte("hello world")),
		"multi_b3":           vnetwork.Blake3Hex([]byte(multiChunk)),
		"canon_str":          string(canon),
		"participant_pubkey": id.ParticipantKey.PublicKeyHex,
		"participant_id":     id.ParticipantID,
		"node_id":            id.NodeID,
		"sig":                sig,
		"submit_str":         string(submitCanon),
		"submit_sig":         submitSig,
		"pop_str":            string(popCanon),
		"pop_sig":            popSig,
		"xfer_str":           string(xferCanon),
		"xfer_sig":           xferSig,
		"web4_str":           string(web4Canon),
		"web4_sig":           web4Sig,
		"agent_pop_str":      string(agentPopCanon),
		"agent_pop_sig":      agentPopSig,
		"web4_read_str":       string(web4ReadCanon),
		"web4_read_sig":       web4ReadSig,
	})
	fmt.Println(string(out))
}
