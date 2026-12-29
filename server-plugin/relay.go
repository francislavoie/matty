package main

import (
	"bytes"
	"context"
	"crypto/aes"
	"crypto/cipher"
	"crypto/rand"
	"encoding/base64"
	"encoding/json"
	"errors"
	"fmt"
	"io"
	"net/http"
	"strings"
	"sync/atomic"
	"time"
)

const (
	// Karya Labs' relay, which holds the keys of the apps in the stores.
	relayService = "https://push.karyalabs.dev"
	// The sealed text is as long as its words only to the next of these, so
	// that its length says little.
	sealedStep = 256
	// What the relay takes, which is what fits into Apple's and Google's 4 KB.
	sealedMost = 3800
)

// sealed is a note for one phone that only that phone can read.
type sealed struct {
	Platform string `json:"platform"`
	Token    string `json:"token"`
	Sandbox  bool   `json:"sandbox"`
	// "alert" for what someone should see now, "quiet" for the rest.
	Kind string `json:"kind"`
	ID   string `json:"id,omitempty"`
	// The words, sealed with the phone's key.
	Data string `json:"data"`
}

// seal writes the note for a phone and seals it with the phone's key
// (AES-256-GCM, a new nonce in front). docs/notifications.md describes it.
func (n note) seal(to device) (sealed, error) {
	s := sealed{
		Platform: to.Platform,
		Token:    to.Token,
		Sandbox:  to.Sandbox,
		Kind:     "quiet",
		ID:       n.id(to),
	}
	if n.kind == noteMessage {
		s.Kind = "alert"
	}
	key, err := base64.StdEncoding.DecodeString(to.Key)
	if err != nil {
		return s, err
	}
	block, err := aes.NewCipher(key)
	if err != nil {
		return s, err
	}
	gcm, err := cipher.NewGCM(block)
	if err != nil {
		return s, err
	}
	words := map[string]any{"v": 1, "type": n.kind, "account": to.Account}
	if n.badge >= 0 {
		words["badge"] = n.badge
	}
	if n.kind != noteBadge {
		words["channel"], words["root"] = n.channel, n.root
	}
	if n.kind == noteMessage {
		words["post"], words["reply"], words["sound"] = n.post, n.reply, n.sound
		words["title"] = n.title
	}
	for body := n.body; ; body = cut(body, max(len([]rune(body))/2, 1)) {
		if n.kind == noteMessage {
			words["body"] = body
		}
		var text bytes.Buffer
		encoder := json.NewEncoder(&text)
		encoder.SetEscapeHTML(false)
		if err := encoder.Encode(words); err != nil {
			return s, err
		}
		text.WriteString(strings.Repeat(" ", (sealedStep-text.Len()%sealedStep)%sealedStep))
		nonce := make([]byte, gcm.NonceSize())
		if _, err := rand.Read(nonce); err != nil {
			return s, err
		}
		s.Data = base64.StdEncoding.EncodeToString(gcm.Seal(nonce, nonce, text.Bytes(), nil))
		if len(s.Data) <= sealedMost {
			return s, nil
		}
		if len([]rune(body)) <= 1 {
			return s, errors.New("a notification is too long without its text")
		}
	}
}

// relay hands sealed notes to Apple and Google for the apps from the stores.
type relay struct {
	client *http.Client
	url    string
	// Between tries.
	pause time.Duration
	// Which phones it has said it reaches.
	apple, android atomic.Bool
}

func newRelay(url string) *relay {
	url = strings.TrimRight(strings.TrimSpace(url), "/")
	if url == "" {
		url = relayService
	}
	return &relay{
		url:   url,
		pause: time.Second,
		client: &http.Client{
			Timeout: 20 * time.Second,
			CheckRedirect: func(*http.Request, []*http.Request) error {
				return http.ErrUseLastResponse
			},
		},
	}
}

func (r *relay) reaches(platform string) bool {
	if platform == platformAndroid {
		return r.android.Load()
	}
	return r.apple.Load()
}

// post asks once, and gives the answer's status and what it said.
func (r *relay) post(ctx context.Context, method, path string, body []byte, into any) (int, error) {
	request, err := http.NewRequestWithContext(ctx, method, r.url+path, bytes.NewReader(body))
	if err != nil {
		return 0, err
	}
	request.Header.Set("Content-Type", "application/json")
	response, err := r.client.Do(request)
	if err != nil {
		return 0, err
	}
	defer response.Body.Close()
	answer, _ := io.ReadAll(io.LimitReader(response.Body, 4096))
	_ = json.Unmarshal(answer, into)
	return response.StatusCode, nil
}

// send hands a note over, more than once when the relay is busy or out of
// reach.
func (r *relay) send(ctx context.Context, s sealed) error {
	body, err := json.Marshal(s)
	if err != nil {
		return err
	}
	for try := 0; ; try++ {
		var said struct{ Reason string }
		status, err := r.post(ctx, http.MethodPost, "/v1/send", body, &said)
		switch {
		case err != nil:
		case status == http.StatusOK:
			return nil
		case status == http.StatusGone:
			return errGone
		case status == http.StatusTooManyRequests, status == http.StatusServiceUnavailable:
			err = fmt.Errorf("the relay answered %d %s", status, said.Reason)
		default:
			return fmt.Errorf("the relay answered %d %s", status, said.Reason)
		}
		if try >= 3 {
			return err
		}
		select {
		case <-ctx.Done():
			return ctx.Err()
		case <-time.After(r.pause << try):
		}
	}
}

// try asks the relay which phones it reaches.
func (r *relay) try(ctx context.Context) error {
	var said struct{ Apple, Android *bool }
	status, err := r.post(ctx, http.MethodGet, "/v1/status", nil, &said)
	if err != nil {
		return fmt.Errorf("cannot reach the relay at %s: %w", r.url, err)
	}
	if status != http.StatusOK || said.Apple == nil || said.Android == nil {
		return fmt.Errorf("there is no relay at %s (it answered %d)", r.url, status)
	}
	r.apple.Store(*said.Apple)
	r.android.Store(*said.Android)
	if !*said.Apple && !*said.Android {
		return fmt.Errorf("the relay at %s has no keys for Apple or Google yet", r.url)
	}
	return nil
}
