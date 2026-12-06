package evechainsdk

import (
	"bufio"
	"context"
	"fmt"
	"net"
	"net/http"
	"testing"
	"time"
)

func TestSubscribeEventsContextValidatesUpgradeAndReceivesEvent(t *testing.T) {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()

	go func() {
		conn, err := listener.Accept()
		if err != nil {
			t.Errorf("accept WebSocket connection: %v", err)
			return
		}
		defer conn.Close()
		reader := bufio.NewReader(conn)
		request, err := http.ReadRequest(reader)
		if err != nil {
			t.Errorf("read WebSocket request: %v", err)
			return
		}
		key := request.Header.Get("Sec-WebSocket-Key")
		if key == "" {
			t.Error("client did not send Sec-WebSocket-Key")
			return
		}
		accept := websocketAcceptKey(key)
		_, err = fmt.Fprintf(conn,
			"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: %s\r\n\r\n",
			accept,
		)
		if err != nil {
			t.Errorf("write WebSocket upgrade response: %v", err)
			return
		}
		payload := []byte("{\"event_type\":\"COMMITTED\"}")
		frame := append([]byte{0x81, byte(len(payload))}, payload...)
		if _, err := conn.Write(frame); err != nil {
			t.Errorf("write WebSocket event: %v", err)
		}
	}()

	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	client := &Client{BaseURL: "http://" + listener.Addr().String()}
	events := make(chan map[string]any, 1)
	if err := client.SubscribeEventsContext(ctx, func(event map[string]any) {
		events <- event
	}); err != nil {
		t.Fatalf("subscribe: %v", err)
	}
	select {
	case event := <-events:
		if event["event_type"] != "COMMITTED" {
			t.Fatalf("unexpected event: %#v", event)
		}
	case <-time.After(2 * time.Second):
		t.Fatal("timed out waiting for WebSocket event")
	}
	cancel()
}

func TestSubscribeEventsContextRejectsInvalidUpgrade(t *testing.T) {
	listener, err := net.Listen("tcp", "127.0.0.1:0")
	if err != nil {
		t.Fatal(err)
	}
	defer listener.Close()

	go func() {
		conn, err := listener.Accept()
		if err != nil {
			return
		}
		defer conn.Close()
		_, _ = http.ReadRequest(bufio.NewReader(conn))
		_, _ = fmt.Fprint(conn, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n")
	}()

	client := &Client{BaseURL: "http://" + listener.Addr().String()}
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Second)
	defer cancel()
	if err := client.SubscribeEventsContext(ctx, func(map[string]any) {}); err == nil {
		t.Fatal("expected invalid WebSocket upgrade to fail")
	}
}
