package evechainsdk

import (
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"path/filepath"
	"sync"
	"testing"
)

func TestIdentityAndVerificationHelpers(t *testing.T) {
	seedP := "1111111111111111111111111111111111111111111111111111111111111111"
	seedN := "2222222222222222222222222222222222222222222222222222222222222222"
	id, err := IdentityFromKeys("go-unit-test", seedP, seedN)
	if err != nil {
		t.Fatalf("IdentityFromKeys failed: %v", err)
	}
	if id.ParticipantID == id.NodeID {
		t.Fatalf("participant and node IDs must be domain separated")
	}

	msg := []byte(`{"a":1,"b":2}`)
	sig, err := id.ParticipantKey.Sign(msg)
	if err != nil {
		t.Fatalf("Sign failed: %v", err)
	}
	ok, err := VerifyEd25519(id.ParticipantKey.PublicKeyHex, msg, sig)
	if err != nil || !ok {
		t.Fatalf("VerifyEd25519 expected true, got ok=%v err=%v", ok, err)
	}

	// Weak keys must be rejected
	if ok, err := VerifyEd25519("0000000000000000000000000000000000000000000000000000000000000000", msg, sig); ok || err == nil {
		t.Fatalf("all-zero public key must be rejected")
	}

	if NormalizeVerificationStatus("verified") != VerificationVerified {
		t.Fatalf("expected VERIFIED")
	}
	if NormalizeVerificationStatus("UNAVAILABLE") != VerificationUnavailable {
		t.Fatalf("expected UNAVAILABLE")
	}
	if NormalizeVerificationStatus("UNKNOWN") != VerificationUnavailable {
		t.Fatalf("unknown must normalize to UNAVAILABLE")
	}
}

func TestClientEndpointsParityAndSignedOperations(t *testing.T) {
	srv := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/v1/network/info":
			_ = json.NewEncoder(w).Encode(NetworkInfo{
				NetworkID:          "vector-sandbox-1",
				NetworkName:        "Sandbox",
				Profile:            "SANDBOX",
				ProtocolVersion:    ProtocolVersion,
				NodeID:             "nod_1",
				PeerID:             "peer_1",
				Height:             3,
				StateRoot:          "root_3",
				QuorumThresholdBps: 6667,
				SignerCount:     4,
			})
		case "/v1/explorer/network":
			_ = json.NewEncoder(w).Encode(map[string]any{"spaces": []any{}, "ghost_entities": []any{}})
		case "/v1/transactions":
			var req map[string]any
			if err := json.NewDecoder(r.Body).Decode(&req); err != nil {
				http.Error(w, err.Error(), http.StatusBadRequest)
				return
			}
			_ = json.NewEncoder(w).Encode(map[string]any{
				"transaction_id": "tx_1",
				"status":         "COMMITTED",
				"request_id":     req["request_id"],
			})
		default:
			http.NotFound(w, r)
		}
	}))
	defer srv.Close()

	id, err := GenerateIdentity("go-client-test")
	if err != nil {
		t.Fatalf("GenerateIdentity failed: %v", err)
	}
	client := NewClient(srv.URL, id, "vector-sandbox-1")
	info, err := client.Connect()
	if err != nil {
		t.Fatalf("Connect failed: %v", err)
	}
	if info.NetworkID != "vector-sandbox-1" {
		t.Fatalf("unexpected network_id %s", info.NetworkID)
	}
	if _, err := client.GetExplorerNetwork(); err != nil {
		t.Fatalf("GetExplorerNetwork failed: %v", err)
	}
	res, err := client.CreateContract("EscrowVault", nil, map[string]any{"max_amount_per_op": 100}, []any{})
	if err != nil {
		t.Fatalf("CreateContract failed: %v", err)
	}
	if res["status"] != "COMMITTED" {
		t.Fatalf("unexpected contract receipt: %v", res)
	}
	if _, err := client.ExecuteLoan("lon_1", "draw", 50); err != nil {
		t.Fatalf("ExecuteLoan failed: %v", err)
	}
}


func TestDurableNonceReservationsSurviveRestartAndSerializeClients(t *testing.T) {
	identity, err := GenerateIdentity("go-durable-nonce")
	if err != nil {
		t.Fatalf("GenerateIdentity failed: %v", err)
	}
	storePath := filepath.Join(t.TempDir(), "request-nonce.json")
	clients := []*Client{
		NewClient("http://127.0.0.1:8080", identity, "nonce-network"),
		NewClient("http://127.0.0.1:8080", identity, "nonce-network"),
	}
	for _, client := range clients {
		client.ConnectedNetworkID = "nonce-network"
		client.NonceStorePath = storePath
	}

	reserved := make(chan uint64, len(clients))
	errors := make(chan error, len(clients))
	var wg sync.WaitGroup
	for _, client := range clients {
		wg.Add(1)
		go func(c *Client) {
			defer wg.Done()
			nonce, reserveErr := c.ReserveNonce()
			if reserveErr != nil {
				errors <- reserveErr
				return
			}
			reserved <- nonce
		}(client)
	}
	wg.Wait()
	close(reserved)
	close(errors)
	for reserveErr := range errors {
		t.Fatalf("ReserveNonce failed: %v", reserveErr)
	}
	got := map[uint64]bool{}
	for nonce := range reserved {
		got[nonce] = true
	}
	if len(got) != 2 || !got[1] || !got[2] {
		t.Fatalf("concurrent clients should reserve unique nonces 1 and 2, got %v", got)
	}

	restarted := NewClient("http://127.0.0.1:8080", identity, "nonce-network")
	restarted.ConnectedNetworkID = "nonce-network"
	restarted.NonceStorePath = storePath
	nonce, err := restarted.ReserveNonce()
	if err != nil {
		t.Fatalf("ReserveNonce after restart failed: %v", err)
	}
	if nonce != 3 {
		t.Fatalf("expected persisted next nonce 3 after restart, got %d", nonce)
	}
}


func TestSubmitOperationAsUsesTheEnrolledAgentSigner(t *testing.T) {
	identity, err := GenerateIdentity("go-agent-operation-participant")
	if err != nil {
		t.Fatalf("GenerateIdentity participant failed: %v", err)
	}
	agent, err := GenerateIdentity("go-agent-operation-signer")
	if err != nil {
		t.Fatalf("GenerateIdentity agent failed: %v", err)
	}

	var submittedActor string
	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/v1/network/info":
			_ = json.NewEncoder(w).Encode(NetworkInfo{
				NetworkID:       "agent-signing-network",
				ProtocolVersion: ProtocolVersion,
				NodeID:          "nod_test",
			})
		case "/v1/transactions":
			var body map[string]any
			if err := json.NewDecoder(r.Body).Decode(&body); err != nil {
				http.Error(w, err.Error(), http.StatusBadRequest)
				return
			}
			submittedActor, _ = body["actor_pubkey"].(string)
			_ = json.NewEncoder(w).Encode(map[string]any{"status": "COMMITTED"})
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()

	client := NewClient(server.URL, identity, "agent-signing-network")
	client.NonceStorePath = filepath.Join(t.TempDir(), "agent-request-nonce.json")
	receipt, err := client.SubmitOperationAs(
		map[string]any{"op": "UpdateEntityMetadata", "payload": map[string]any{"entity_id": "ent_test"}},
		agent.ParticipantKey.PublicKeyHex,
		agent.ParticipantKey.Sign,
	)
	if err != nil {
		t.Fatalf("SubmitOperationAs failed: %v", err)
	}
	if receipt["status"] != "COMMITTED" {
		t.Fatalf("unexpected operation receipt: %v", receipt)
	}
	if submittedActor != agent.ParticipantKey.PublicKeyHex {
		t.Fatalf("transaction actor mismatch: got %q, want enrolled agent key %q", submittedActor, agent.ParticipantKey.PublicKeyHex)
	}
}

func TestActorNonceReservationsUseIndependentDurableSequences(t *testing.T) {
	identity, err := GenerateIdentity("go-agent-nonce-participant")
	if err != nil {
		t.Fatalf("GenerateIdentity participant failed: %v", err)
	}
	agent, err := GenerateIdentity("go-agent-nonce-signer")
	if err != nil {
		t.Fatalf("GenerateIdentity agent failed: %v", err)
	}
	storePath := filepath.Join(t.TempDir(), "participant-nonce.json")
	client := NewClient("http://127.0.0.1:8080", identity, "actor-nonce-network")
	client.ConnectedNetworkID = "actor-nonce-network"
	client.NonceStorePath = storePath

	participantFirst, err := client.ReserveNonce()
	if err != nil {
		t.Fatalf("ReserveNonce participant failed: %v", err)
	}
	agentFirst, err := client.ReserveNonceFor(agent.ParticipantKey.PublicKeyHex)
	if err != nil {
		t.Fatalf("ReserveNonceFor agent failed: %v", err)
	}
	agentSecond, err := client.ReserveNonceFor(agent.ParticipantKey.PublicKeyHex)
	if err != nil {
		t.Fatalf("second ReserveNonceFor agent failed: %v", err)
	}
	participantSecond, err := client.ReserveNonce()
	if err != nil {
		t.Fatalf("second ReserveNonce participant failed: %v", err)
	}
	if participantFirst != 1 || participantSecond != 2 {
		t.Fatalf("participant sequence should be 1,2; got %d,%d", participantFirst, participantSecond)
	}
	if agentFirst != 1 || agentSecond != 2 {
		t.Fatalf("agent sequence should be 1,2; got %d,%d", agentFirst, agentSecond)
	}

	restarted := NewClient("http://127.0.0.1:8080", identity, "actor-nonce-network")
	restarted.ConnectedNetworkID = "actor-nonce-network"
	restarted.NonceStorePath = storePath
	agentThird, err := restarted.ReserveNonceFor(agent.ParticipantKey.PublicKeyHex)
	if err != nil {
		t.Fatalf("agent nonce reservation after restart failed: %v", err)
	}
	if agentThird != 3 {
		t.Fatalf("expected agent nonce 3 after restart, got %d", agentThird)
	}
}


func TestCanonicalJSONPreservesU128JsonNumber(t *testing.T) {
	const maxU128 = "340282366920938463463374607431768211455"
	encoded, err := CanonicalJSONBytes(map[string]any{
		"amount": json.Number(maxU128),
	})
	if err != nil {
		t.Fatalf("CanonicalJSONBytes rejected a decimal u128 json.Number: %v", err)
	}
	expected := `{"amount":` + maxU128 + `}`
	if string(encoded) != expected {
		t.Fatalf("u128 JSON number was not preserved: got %s want %s", encoded, expected)
	}
}

// TestJoinPreservesCompleteChallengeEnvelope verifies that the Go SDK forwards
// every field from the server-issued challenge and signs the same join payload
// expected by the Rust runtime.
func TestJoinPreservesCompleteChallengeEnvelope(t *testing.T) {
	identity, err := GenerateIdentity("go-join-challenge-envelope")
	if err != nil {
		t.Fatalf("GenerateIdentity failed: %v", err)
	}

	nonce := "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
	challenge := ParticipantChallenge{
		ChallengeID: "chl_" + nonce[:24],
		NetworkID:   "go-join-network",
		Nonce:       nonce,
		IssuedAtMs:  1700000000000,
		ExpiresAtMs: 1700000300000,
	}
	var joinReceived bool

	server := httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		w.Header().Set("Content-Type", "application/json")
		switch r.URL.Path {
		case "/v1/network/info":
			_ = json.NewEncoder(w).Encode(NetworkInfo{
				NetworkID:       challenge.NetworkID,
				ProtocolVersion: ProtocolVersion,
			})
		case "/v1/participants/challenge":
			_ = json.NewEncoder(w).Encode(challenge)
		case "/v1/participants/join":
			var request struct {
				ChallengeID          string              `json:"challenge_id"`
				ParticipantPubkey    string              `json:"participant_pubkey"`
				NodePubkey           string              `json:"node_pubkey"`
				RequestedScopes      []string            `json:"requested_scopes"`
				ParticipantSignature string              `json:"participant_signature"`
				NodeSignature        string              `json:"node_signature"`
				Challenge            ParticipantChallenge `json:"challenge"`
			}
			if err := json.NewDecoder(r.Body).Decode(&request); err != nil {
				http.Error(w, err.Error(), http.StatusBadRequest)
				return
			}
			if request.Challenge != challenge || request.ChallengeID != challenge.ChallengeID {
				http.Error(w, "join request omitted or changed challenge metadata", http.StatusUnprocessableEntity)
				return
			}
			if request.ParticipantPubkey != identity.ParticipantKey.PublicKeyHex ||
				request.NodePubkey != identity.NodeKey.PublicKeyHex {
				http.Error(w, "join request identity mismatch", http.StatusUnprocessableEntity)
				return
			}
			message, err := CanonicalJSONBytes(map[string]any{
				"challenge_id":       challenge.ChallengeID,
				"network_id":         challenge.NetworkID,
				"node_pubkey":        request.NodePubkey,
				"nonce":              challenge.Nonce,
				"participant_pubkey": request.ParticipantPubkey,
				"requested_scopes":   request.RequestedScopes,
			})
			if err != nil {
				http.Error(w, err.Error(), http.StatusInternalServerError)
				return
			}
			participantOK, err := VerifyEd25519(request.ParticipantPubkey, message, request.ParticipantSignature)
			if err != nil || !participantOK {
				http.Error(w, "invalid participant join signature", http.StatusUnprocessableEntity)
				return
			}
			nodeOK, err := VerifyEd25519(request.NodePubkey, message, request.NodeSignature)
			if err != nil || !nodeOK {
				http.Error(w, "invalid node join signature", http.StatusUnprocessableEntity)
				return
			}
			joinReceived = true
			_ = json.NewEncoder(w).Encode(map[string]any{"status": "JOINED"})
		default:
			http.NotFound(w, r)
		}
	}))
	defer server.Close()

	client := NewClient(server.URL, identity, challenge.NetworkID)
	result, err := client.Join([]string{"NETWORK"})
	if err != nil {
		t.Fatalf("Join failed: %v", err)
	}
	if !joinReceived {
		t.Fatal("server did not receive the complete signed join request")
	}
	if result["status"] != "JOINED" {
		t.Fatalf("unexpected join result: %v", result)
	}
}

