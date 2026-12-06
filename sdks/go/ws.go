package evechainsdk

import (
	"bufio"
	"context"
	"crypto/rand"
	"crypto/sha1"
	"crypto/subtle"
	"crypto/tls"
	"encoding/base64"
	"encoding/binary"
	"encoding/json"
	"fmt"
	"io"
	"net"
	"net/http"
	"net/url"
	"strings"
	"time"
)

const maxWebSocketMessageBytes = 4 << 20

// SubscribeEvents opens a WebSocket stream to /v1/ws and invokes callback for
// each JSON event. Use SubscribeEventsContext when the caller needs to stop it.
func (c *Client) SubscribeEvents(callback func(map[string]any)) error {
	return c.SubscribeEventsContext(context.Background(), callback)
}

// SubscribeEventsContext subscribes over ws:// or verified wss://. The
// function returns after the HTTP upgrade succeeds; cancellation closes the
// connection and stops the reader goroutine.
func (c *Client) SubscribeEventsContext(ctx context.Context, callback func(map[string]any)) error {
	if callback == nil {
		return fmt.Errorf("WebSocket event callback is required")
	}
	u, err := url.Parse(c.BaseURL)
	if err != nil {
		return fmt.Errorf("parse Evechain API URL: %w", err)
	}
	if u.User != nil || u.Hostname() == "" {
		return fmt.Errorf("Evechain API URL must contain a host and no embedded credentials")
	}
	if u.Scheme != "http" && u.Scheme != "https" {
		return fmt.Errorf("unsupported Evechain API URL scheme %q; expected http or https", u.Scheme)
	}

	port := u.Port()
	if port == "" {
		if u.Scheme == "https" {
			port = "443"
		} else {
			port = "80"
		}
	}
	address := net.JoinHostPort(u.Hostname(), port)
	dialer := &net.Dialer{Timeout: 10 * time.Second}
	conn, err := dialer.DialContext(ctx, "tcp", address)
	if err != nil {
		return fmt.Errorf("connect to Evechain WebSocket endpoint: %w", err)
	}
	if u.Scheme == "https" {
		tlsConn := tls.Client(conn, &tls.Config{
			MinVersion: tls.VersionTLS12,
			ServerName: u.Hostname(),
		})
		if err := tlsConn.HandshakeContext(ctx); err != nil {
			_ = conn.Close()
			return fmt.Errorf("establish verified TLS connection: %w", err)
		}
		conn = tlsConn
	}

	keyBytes := make([]byte, 16)
	if _, err := rand.Read(keyBytes); err != nil {
		_ = conn.Close()
		return fmt.Errorf("create WebSocket handshake key: %w", err)
	}
	wsKey := base64.StdEncoding.EncodeToString(keyBytes)
	path := strings.TrimRight(u.EscapedPath(), "/") + "/v1/ws"
	if path == "" {
		path = "/v1/ws"
	}
	if u.RawQuery != "" {
		path += "?" + u.RawQuery
	}
	hostHeader := u.Host
	if hostHeader == "" {
		hostHeader = u.Hostname()
	}
	if err := conn.SetDeadline(time.Now().Add(10 * time.Second)); err != nil {
		_ = conn.Close()
		return fmt.Errorf("set WebSocket handshake deadline: %w", err)
	}
	request := fmt.Sprintf(
		"GET %s HTTP/1.1\r\nHost: %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n",
		path, hostHeader, wsKey,
	)
	if _, err := io.WriteString(conn, request); err != nil {
		_ = conn.Close()
		return fmt.Errorf("write WebSocket handshake: %w", err)
	}

	reader := bufio.NewReader(conn)
	response, err := http.ReadResponse(reader, &http.Request{Method: http.MethodGet})
	if err != nil {
		_ = conn.Close()
		return fmt.Errorf("read WebSocket handshake response: %w", err)
	}
	expectedAccept := websocketAcceptKey(wsKey)
	if response.StatusCode != http.StatusSwitchingProtocols ||
		!strings.EqualFold(strings.TrimSpace(response.Header.Get("Upgrade")), "websocket") ||
		!headerContainsToken(response.Header.Get("Connection"), "upgrade") ||
		subtle.ConstantTimeCompare([]byte(response.Header.Get("Sec-WebSocket-Accept")), []byte(expectedAccept)) != 1 {
		_ = conn.Close()
		return fmt.Errorf("Evechain endpoint rejected WebSocket upgrade (HTTP %s)", response.Status)
	}
	if err := conn.SetDeadline(time.Time{}); err != nil {
		_ = conn.Close()
		return fmt.Errorf("clear WebSocket handshake deadline: %w", err)
	}

	done := make(chan struct{})
	go func() {
		select {
		case <-ctx.Done():
			_ = conn.Close()
		case <-done:
		}
	}()
	go func() {
		defer close(done)
		defer conn.Close()
		if err := readWebSocketEvents(reader, conn, callback); err != nil && ctx.Err() == nil {
			// A subscription is long-lived. The read goroutine cannot return an
			// error through SubscribeEventsContext after the upgrade has succeeded.
			// Closing the socket terminates the subscription deterministically.
			_ = conn.Close()
		}
	}()
	return nil
}

func websocketAcceptKey(key string) string {
	sum := sha1.Sum([]byte(key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11"))
	return base64.StdEncoding.EncodeToString(sum[:])
}

func headerContainsToken(value, token string) bool {
	for _, item := range strings.Split(value, ",") {
		if strings.EqualFold(strings.TrimSpace(item), token) {
			return true
		}
	}
	return false
}

func readWebSocketEvents(reader *bufio.Reader, conn net.Conn, callback func(map[string]any)) error {
	var fragmented []byte
	var fragmentedOpcode byte
	for {
		fin, opcode, payload, err := readServerWebSocketFrame(reader)
		if err != nil {
			return err
		}
		switch opcode {
		case 0x8: // close
			_ = writeClientWebSocketFrame(conn, 0x8, payload)
			return nil
		case 0x9: // ping
			if err := writeClientWebSocketFrame(conn, 0xA, payload); err != nil {
				return err
			}
		case 0xA: // pong
			continue
		case 0x1, 0x2: // text or binary data
			if fragmentedOpcode != 0 {
				return fmt.Errorf("received a new WebSocket data frame before the prior fragmented message completed")
			}
			if fin {
				dispatchWebSocketMessage(opcode, payload, callback)
				continue
			}
			fragmentedOpcode = opcode
			fragmented = append(fragmented[:0], payload...)
		case 0x0: // continuation
			if fragmentedOpcode == 0 {
				return fmt.Errorf("received unexpected WebSocket continuation frame")
			}
			if len(fragmented)+len(payload) > maxWebSocketMessageBytes {
				return fmt.Errorf("fragmented WebSocket message exceeds %d-byte limit", maxWebSocketMessageBytes)
			}
			fragmented = append(fragmented, payload...)
			if fin {
				dispatchWebSocketMessage(fragmentedOpcode, fragmented, callback)
				fragmented = nil
				fragmentedOpcode = 0
			}
		default:
			return fmt.Errorf("unsupported WebSocket opcode 0x%x", opcode)
		}
	}
}

func dispatchWebSocketMessage(opcode byte, payload []byte, callback func(map[string]any)) {
	if opcode != 0x1 {
		return
	}
	var event map[string]any
	if json.Unmarshal(payload, &event) == nil {
		callback(event)
	}
}

func readServerWebSocketFrame(reader *bufio.Reader) (bool, byte, []byte, error) {
	var header [2]byte
	if _, err := io.ReadFull(reader, header[:]); err != nil {
		return false, 0, nil, err
	}
	if header[0]&0x70 != 0 {
		return false, 0, nil, fmt.Errorf("WebSocket frame uses unsupported extension bits")
	}
	if header[1]&0x80 != 0 {
		return false, 0, nil, fmt.Errorf("server WebSocket frame must not be masked")
	}
	fin := header[0]&0x80 != 0
	opcode := header[0] & 0x0F
	length := uint64(header[1] & 0x7F)
	switch length {
	case 126:
		var extended uint16
		if err := binary.Read(reader, binary.BigEndian, &extended); err != nil {
			return false, 0, nil, err
		}
		length = uint64(extended)
	case 127:
		if err := binary.Read(reader, binary.BigEndian, &length); err != nil {
			return false, 0, nil, err
		}
		if length&(uint64(1)<<63) != 0 {
			return false, 0, nil, fmt.Errorf("invalid WebSocket 64-bit payload length")
		}
	}
	if length > maxWebSocketMessageBytes {
		return false, 0, nil, fmt.Errorf("WebSocket frame exceeds %d-byte limit", maxWebSocketMessageBytes)
	}
	if opcode >= 0x8 && (!fin || length > 125) {
		return false, 0, nil, fmt.Errorf("invalid fragmented or oversized WebSocket control frame")
	}
	payload := make([]byte, int(length))
	if _, err := io.ReadFull(reader, payload); err != nil {
		return false, 0, nil, err
	}
	return fin, opcode, payload, nil
}

func writeClientWebSocketFrame(conn net.Conn, opcode byte, payload []byte) error {
	if opcode >= 0x8 && len(payload) > 125 {
		return fmt.Errorf("WebSocket control frame exceeds 125-byte limit")
	}
	mask := make([]byte, 4)
	if _, err := rand.Read(mask); err != nil {
		return err
	}
	header := []byte{0x80 | opcode}
	switch {
	case len(payload) < 126:
		header = append(header, 0x80|byte(len(payload)))
	case len(payload) <= 65535:
		header = append(header, 0x80|126, byte(len(payload)>>8), byte(len(payload)))
	default:
		header = append(header, 0x80|127)
		var extended [8]byte
		binary.BigEndian.PutUint64(extended[:], uint64(len(payload)))
		header = append(header, extended[:]...)
	}
	header = append(header, mask...)
	masked := make([]byte, len(payload))
	for i, value := range payload {
		masked[i] = value ^ mask[i%4]
	}
	if err := writeAll(conn, header); err != nil {
		return err
	}
	return writeAll(conn, masked)
}

func writeAll(writer io.Writer, data []byte) error {
	for len(data) > 0 {
		n, err := writer.Write(data)
		if err != nil {
			return err
		}
		if n == 0 {
			return io.ErrShortWrite
		}
		data = data[n:]
	}
	return nil
}
