package main

import (
	"fmt"
	"log"
	"os"

	vnetwork "github.com/vnetworkx/vnetwork-sdk-go"
)

func main() {
	endpoint := os.Getenv("VNETWORK_ENDPOINT")
	if endpoint == "" {
		endpoint = "http://127.0.0.1:8080"
	}
	networkID := os.Getenv("VNETWORK_NETWORK_ID")
	if networkID == "" {
		networkID = "vector-devnet-1"
	}

	identity, err := vnetwork.GenerateIdentity("go-sdk-participant")
	if err != nil {
		log.Fatal(err)
	}
	if identity.ParticipantKey.PublicKeyHex == identity.NodeKey.PublicKeyHex {
		log.Fatal("participant and node keys must remain distinct")
	}

	client := vnetwork.NewClient(endpoint, identity, networkID)
	info, err := client.Connect()
	if err != nil {
		log.Fatal(err)
	}
	fmt.Printf("Connected via Go SDK to %s (height=%d)\n", info.NetworkID, info.Height)

	joinRes, err := client.Join([]string{"NETWORK"})
	if err != nil {
		log.Fatal(err)
	}
	pMap := joinRes["participant"].(map[string]any)
	fmt.Printf("Joined NETWORK-only participant: %s\n", pMap["participant_id"])

	var sub vnetwork.ProgramSubmission
	if len(os.Args) > 1 {
		sub, err = client.SubmitVxFile(os.Args[1])
	} else {
		sub, err = client.SubmitProgram("go_read_only_acceptance.vx", "query network;\nverify proof network;\n", nil)
	}
	if err != nil {
		log.Fatal(err)
	}
	if sub.Status != "COMMITTED" {
		log.Fatalf("expected COMMITTED, got %s", sub.Status)
	}
	if sub.ConsensusCertificate == nil || sub.FinalStateRoot == nil ||
		*sub.FinalStateRoot == "" || len(sub.ResultingEventIDs) == 0 {
		log.Fatal("committed program is missing its quorum certificate, state root, or event IDs")
	}
	fmt.Printf("Committed Go program %s (events=%d)\n", sub.ProgramID, len(sub.ResultingEventIDs))

	proofs, err := client.GetLedgerProofs()
	if err != nil {
		log.Fatal(err)
	}
	if chainValid, ok := proofs["chain_valid"].(bool); !ok || !chainValid {
		log.Fatalf("ledger proof check failed: %#v", proofs)
	}
	fmt.Printf("Go SDK workflow succeeded (proofs=%v events)\n", proofs["event_count"])
}
