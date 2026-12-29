package main

import (
	"crypto/aes"
	"crypto/cipher"
	"encoding/base64"
	"encoding/json"
	"net/http"
	"net/http/httptest"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/mattermost/mattermost/server/public/model"
)

// The key of the phone in these tests, and of the one that the phone apps
// open in theirs (ios/RunnerTests, android-walk).
var phoneKey = base64.StdEncoding.EncodeToString([]byte("\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f"))

const androidToken = "fXample_token-of:APA91bGoogle_0123456789abcdefghijklmnopqrstuvwxyz"

// fakeRelay stands in for Karya Labs' relay.
type fakeRelay struct {
	*httptest.Server
	arrived chan sealed
	mu      sync.Mutex
	// What to answer to the next ones, instead of taking them.
	statuses []int
	status   string
}

func startRelay(t *testing.T) *fakeRelay {
	t.Helper()
	f := &fakeRelay{arrived: make(chan sealed, 100), status: `{"apple":true,"android":true}`}
	f.Server = httptest.NewServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		f.mu.Lock()
		defer f.mu.Unlock()
		if r.Method+" "+r.URL.Path == "GET /v1/status" {
			_, _ = w.Write([]byte(f.status))
			return
		}
		if r.Method+" "+r.URL.Path != "POST /v1/send" {
			w.WriteHeader(http.StatusNotFound)
			return
		}
		if len(f.statuses) > 0 {
			w.WriteHeader(f.statuses[0])
			f.statuses = f.statuses[1:]
			return
		}
		var s sealed
		if json.NewDecoder(r.Body).Decode(&s) != nil {
			w.WriteHeader(http.StatusBadRequest)
			return
		}
		f.arrived <- s
		_, _ = w.Write([]byte("{}"))
	}))
	t.Cleanup(f.Close)
	return f
}

func (f *fakeRelay) answer(statuses ...int) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.statuses = statuses
}

func (f *fakeRelay) next(t *testing.T) sealed {
	t.Helper()
	select {
	case s := <-f.arrived:
		return s
	case <-time.After(5 * time.Second):
		t.Fatal("nothing arrived")
		return sealed{}
	}
}

// open is what the phone does with what arrives.
func open(t *testing.T, data, key string) string {
	t.Helper()
	raw, err := base64.StdEncoding.DecodeString(data)
	if err != nil {
		t.Fatal(err)
	}
	secret, _ := base64.StdEncoding.DecodeString(key)
	block, _ := aes.NewCipher(secret)
	gcm, _ := cipher.NewGCM(block)
	text, err := gcm.Open(nil, raw[:gcm.NonceSize()], raw[gcm.NonceSize():], nil)
	if err != nil {
		t.Fatal(err)
	}
	if len(text)%sealedStep != 0 {
		t.Fatal("its length says how long the words are: ", len(text))
	}
	return string(text)
}

// withRelay is start with the relay beside the server's own key, which is
// for the app "app".
func withRelay(t *testing.T) (*Plugin, *server, *fakeApple, *fakeRelay) {
	t.Helper()
	p, api, apple := start(t)
	fake := startRelay(t)
	p.relay = newRelay(fake.URL + "/")
	p.relay.pause = time.Millisecond
	if err := p.relay.try(t.Context()); err != nil {
		t.Fatal(err)
	}
	return p, api, apple, fake
}

func keep(t *testing.T, p *Plugin, session string, d device) {
	t.Helper()
	body, _ := json.Marshal(d)
	if status, said := call(p, ada, session, "PUT", "/api/v1/device", string(body)); status != http.StatusOK {
		t.Fatal(status, said)
	}
}

func TestTheStoresAppsGetTheirsSealed(t *testing.T) {
	p, api, apple, relay := withRelay(t)
	keep(t, p, "phone", device{Platform: platformApple, App: "dev.karyalabs.matty", Key: phoneKey, Token: one, Account: "work"})
	keep(t, p, "tablet", device{Platform: platformAndroid, App: "dev.karyalabs.matty", Key: phoneKey, Token: androidToken, Account: "work"})

	p.NotificationWillBePushed(message("@cyd: <Shall> we call them? :tada:"), ada)
	got := map[string]sealed{}
	for range 2 {
		s := relay.next(t)
		got[s.Platform] = s
	}
	for platform, token := range map[string]string{platformApple: one, platformAndroid: androidToken} {
		s := got[platform]
		if s.Token != token || s.Kind != "alert" || len(s.ID) != 32 || s.Sandbox {
			t.Fatalf("%+v", s)
		}
		var words any
		if err := json.Unmarshal([]byte(open(t, s.Data, phoneKey)), &words); err != nil {
			t.Fatal(err)
		}
		same(t, words, `{
			"v": 1, "type": "message", "account": "work", "channel": "hiring", "root": "root",
			"post": "post", "reply": "root", "title": "Hiring",
			"body": "@cyd: <Shall> we call them? 🎉", "sound": true, "badge": 3
		}`)
	}
	if got[platformApple].ID == got[platformAndroid].ID {
		t.Fatal("two phones share an id")
	}
	// Nothing of it is outside the sealed part.
	if all, _ := json.Marshal(got); strings.Contains(string(all), "Hiring") || strings.Contains(string(all), "hiring") {
		t.Fatal(string(all))
	}

	// Read elsewhere, and only the count.
	p.NotificationWillBePushed(&model.PushNotification{Type: model.PushTypeClear, ChannelId: "hiring", Badge: 0}, ada)
	p.NotificationWillBePushed(&model.PushNotification{Type: model.PushTypeUpdateBadge, ChannelId: "hiring", Badge: 2}, ada)
	for _, want := range []string{
		`{"v": 1, "type": "clear", "account": "work", "channel": "hiring", "root": "", "badge": 0}`,
		`{"v": 1, "type": "clear", "account": "work", "channel": "hiring", "root": "", "badge": 0}`,
		`{"v": 1, "type": "badge", "account": "work", "badge": 2}`,
		`{"v": 1, "type": "badge", "account": "work", "badge": 2}`,
	} {
		s := relay.next(t)
		if s.Kind != "quiet" || s.ID != "" {
			t.Fatalf("%+v", s)
		}
		var words any
		_ = json.Unmarshal([]byte(open(t, s.Data, phoneKey)), &words)
		same(t, words, want)
	}

	// The longest there is still fits, with less of its text.
	long := message(strings.Repeat("🎉", 600))
	long.ChannelName = strings.Repeat("🎉", 200)
	p.NotificationWillBePushed(long, ada)
	for range 2 {
		s := relay.next(t)
		var words struct{ Body string }
		_ = json.Unmarshal([]byte(open(t, s.Data, phoneKey)), &words)
		if len(s.Data) > sealedMost || !strings.HasSuffix(words.Body, "🎉…") {
			t.Fatal(len(s.Data), words.Body)
		}
	}

	// A busy relay is asked again, and a phone that is gone is forgotten.
	relay.answer(http.StatusServiceUnavailable, http.StatusTooManyRequests, http.StatusOK, http.StatusGone)
	p.NotificationWillBePushed(message("Once more"), ada)
	for range 100 {
		if devices, _, _ := p.devices(ada); len(devices) == 1 {
			break
		}
		time.Sleep(10 * time.Millisecond)
	}
	if devices, _, _ := p.devices(ada); len(devices) != 1 {
		t.Fatal(devices)
	}
	select {
	case a := <-apple.arrived:
		t.Fatal("went to Apple with the server's own key: ", a)
	default:
	}
	if len(api.warnings) != 0 {
		t.Fatal(api.warnings)
	}
}

func TestEachAppGetsItsOwnWay(t *testing.T) {
	p, _, apple, relay := withRelay(t)
	// The server's key is for "app": that one needs no relay, also with a key.
	keep(t, p, "phone", device{Platform: platformApple, App: "app", Key: phoneKey, Token: one, Account: "own"})
	keep(t, p, "tablet", device{Platform: platformApple, App: "dev.karyalabs.matty", Key: phoneKey, Token: two, Account: "store"})
	p.NotificationWillBePushed(message("Hello"), ada)
	if a := next(t, apple); a.token != one {
		t.Fatal(a)
	}
	if s := relay.next(t); s.Token != two {
		t.Fatal(s)
	}

	status := func(query string) string {
		_, said := call(p, ada, "phone", "GET", "/api/v1/status"+query, "")
		return said
	}
	for query, want := range map[string]bool{
		"":                              true,
		"?platform=apple&app=app":       true,
		"?platform=apple&app=other":     true,
		"?platform=android&app=other":   true,
		"?platform=android&app=app":     true,
		"?platform=windows&app=another": true,
	} {
		if got := status(query) == `{"ready":true}`; got != want {
			t.Error(query, status(query))
		}
	}
	// The relay has no key for Google.
	relay.status = `{"apple":true,"android":false}`
	if err := p.relay.try(t.Context()); err != nil {
		t.Fatal(err)
	}
	if status("?platform=android&app=other") != `{"ready":false}` || status("?platform=apple&app=other") != `{"ready":true}` {
		t.Fatal(status("?platform=android&app=other"))
	}
	// Without the relay only the server's own app is left.
	p.relay = nil
	if status("?platform=apple&app=other") != `{"ready":false}` || status("?platform=apple&app=app") != `{"ready":true}` {
		t.Fatal(status("?platform=apple&app=other"))
	}
	p.NotificationWillBePushed(message("Hello again"), ada)
	if a := next(t, apple); a.token != one {
		t.Fatal(a)
	}
}

func TestOnlyAPhoneThatCanOpenThemIsKept(t *testing.T) {
	p, api, _, _ := withRelay(t)
	for _, d := range []device{
		{Platform: platformAndroid, Token: androidToken, Account: "a"},
		{Platform: platformAndroid, Key: phoneKey, Token: one + "/", Account: "a"},
		{Platform: platformApple, Key: phoneKey, Token: androidToken, Account: "a"},
		{Platform: platformApple, Key: "short", Token: one, Account: "a"},
		{Platform: platformApple, Key: phoneKey[:20], Token: one, Account: "a"},
		{Platform: "windows", Key: phoneKey, Token: one, Account: "a"},
		{Platform: platformApple, App: strings.Repeat("a", 300), Token: one, Account: "a"},
	} {
		body, _ := json.Marshal(d)
		if status, _ := call(p, ada, "phone", "PUT", "/api/v1/device", string(body)); status != http.StatusBadRequest {
			t.Errorf("%+v was kept", d)
		}
	}
	if len(api.stored) != 0 {
		t.Fatal(api.stored)
	}
}

func TestTheRelaysAnswers(t *testing.T) {
	fake := startRelay(t)
	relay := newRelay(fake.URL)
	for status, want := range map[string]string{
		`{"apple":false,"android":false}`: "no keys",
		`<html>`:                          "no relay at",
	} {
		fake.status = status
		if err := relay.try(t.Context()); err == nil || !strings.Contains(err.Error(), want) {
			t.Fatal(status, err)
		}
	}
	fake.Close()
	if err := relay.try(t.Context()); err == nil || !strings.Contains(err.Error(), "cannot reach") {
		t.Fatal(err)
	}
	if newRelay(" ").url != relayService {
		t.Fatal("no relay unless one is entered")
	}
}

// What the phone apps open in their own tests is what seal makes.
func TestThePhonesOpenIt(t *testing.T) {
	const data = "ZGVmZ2hpamtsbW5vMzmoREPYerxKGy+N+F9IkCexdWvsCdFehbDPK5TWyzy202KoOGbrd8fcV1yVI77hfiP5ilAmJAaZnsH5juXEqCSuuGa3JVVg503XYXK7E8pGCnBb0+e35P3dFLQUYDpztFPiT0lhmgzWirK8gDeamBMJrD21EM1Y11upk47bf6kSzOndCEAnCeVrNGrt+X64tIeaNDEo46gRwhYsjH2FjfURVDT5rMGJH2eBB3P6Kuy6077GQt027UJ1Yz2nrD2sq0thj4ovR3xiX0tDZRrSKGBotiKneCyd0jgi9MzFMctuB4LbgqULHjqMfPGIdaDxcPYni9Pkzevn0DpLAh7au/3NAQKNKBM8pi+WP6OQ7Z4="
	var theirs, ours any
	if err := json.Unmarshal([]byte(open(t, data, phoneKey)), &theirs); err != nil {
		t.Fatal(err)
	}
	n := note{
		kind: noteMessage, channel: "c1", post: "p1", reply: "p1", title: "Town Square",
		body: "@grace: Shall we ship it? 🎉", sound: true, badge: 3,
	}
	s, err := n.seal(device{Platform: platformApple, Key: phoneKey, Token: one, Account: "https://chat.example.com/ada"})
	if err != nil {
		t.Fatal(err)
	}
	_ = json.Unmarshal([]byte(open(t, s.Data, phoneKey)), &ours)
	text, _ := json.Marshal(theirs)
	same(t, ours, string(text))
}
