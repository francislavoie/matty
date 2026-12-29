package main

import (
	"bytes"
	"crypto/ecdsa"
	"crypto/elliptic"
	"crypto/rand"
	"crypto/sha256"
	"crypto/x509"
	"encoding/base64"
	"encoding/json"
	"encoding/pem"
	"math/big"
	"net/http"
	"net/http/httptest"
	"slices"
	"strings"
	"sync"
	"testing"
	"time"

	"github.com/mattermost/mattermost/server/public/model"
	"github.com/mattermost/mattermost/server/public/plugin"
)

var (
	ada  = strings.Repeat("a", 26)
	bea  = strings.Repeat("b", 26)
	one  = strings.Repeat("1", 64)
	two  = strings.Repeat("2", 64)
	hour = time.Hour.Milliseconds()
)

// server is the part of the Mattermost server that the plugin uses.
type server struct {
	plugin.API
	mu       sync.Mutex
	settings settings
	stored   map[string][]byte
	sessions map[string]*model.Session
	admin    string
	warnings []string
	// Runs before a change is stored, as if someone else was faster.
	meanwhile func()
}

func (s *server) LoadPluginConfiguration(into any) error {
	*into.(*settings) = s.settings
	return nil
}

func (s *server) KVGet(key string) ([]byte, *model.AppError) {
	s.mu.Lock()
	defer s.mu.Unlock()
	return s.stored[key], nil
}

func (s *server) KVCompareAndSet(key string, old, new []byte) (bool, *model.AppError) {
	if meanwhile := s.meanwhile; meanwhile != nil {
		s.meanwhile = nil
		meanwhile()
	}
	s.mu.Lock()
	defer s.mu.Unlock()
	if !bytes.Equal(s.stored[key], old) {
		return false, nil
	}
	s.stored[key] = new
	return true, nil
}

func (s *server) KVCompareAndDelete(key string, old []byte) (bool, *model.AppError) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if !bytes.Equal(s.stored[key], old) {
		return false, nil
	}
	delete(s.stored, key)
	return true, nil
}

func (s *server) GetSession(id string) (*model.Session, *model.AppError) {
	s.mu.Lock()
	defer s.mu.Unlock()
	if session := s.sessions[id]; session != nil {
		return session, nil
	}
	return nil, model.NewAppError("GetSession", "none", nil, "", http.StatusBadRequest)
}

func (s *server) end(session string) {
	s.mu.Lock()
	defer s.mu.Unlock()
	delete(s.sessions, session)
}

func (s *server) HasPermissionTo(user string, _ *model.Permission) bool { return user == s.admin }

func (s *server) LogInfo(string, ...any) {}
func (s *server) LogWarn(text string, about ...any) {
	s.mu.Lock()
	defer s.mu.Unlock()
	for _, about := range about {
		text += " " + about.(string)
	}
	s.warnings = append(s.warnings, text)
}
func (s *server) LogError(text string, about ...any) { s.LogWarn(text, about...) }

type arrival struct {
	token  string
	header http.Header
	body   map[string]any
}

// fakeApple stands in for Apple's service.
type fakeApple struct {
	*httptest.Server
	arrived chan arrival
	mu      sync.Mutex
	// What to answer to the next ones, instead of taking them.
	refusals []refusal
}

func (f *fakeApple) refuse(refusals ...refusal) {
	f.mu.Lock()
	defer f.mu.Unlock()
	f.refusals = refusals
}

func newKey(t *testing.T) (*ecdsa.PrivateKey, string) {
	t.Helper()
	key, err := ecdsa.GenerateKey(elliptic.P256(), rand.Reader)
	if err != nil {
		t.Fatal(err)
	}
	der, err := x509.MarshalPKCS8PrivateKey(key)
	if err != nil {
		t.Fatal(err)
	}
	return key, string(pem.EncodeToMemory(&pem.Block{Type: "PRIVATE KEY", Bytes: der}))
}

func startApple(t *testing.T, key *ecdsa.PublicKey) *fakeApple {
	t.Helper()
	f := &fakeApple{arrived: make(chan arrival, 100)}
	f.Server = httptest.NewUnstartedServer(http.HandlerFunc(func(w http.ResponseWriter, r *http.Request) {
		refuse := func(status int, reason string) {
			w.WriteHeader(status)
			_ = json.NewEncoder(w).Encode(map[string]string{"reason": reason})
		}
		f.mu.Lock()
		if len(f.refusals) > 0 {
			no := f.refusals[0]
			f.refusals = f.refusals[1:]
			f.mu.Unlock()
			refuse(no.status, no.reason)
			return
		}
		f.mu.Unlock()
		token := strings.TrimPrefix(r.URL.Path, "/3/device/")
		switch {
		case !isSigned(r.Header.Get("authorization"), key):
			refuse(http.StatusForbidden, "InvalidProviderToken")
		case strings.Trim(token, "0") == "":
			refuse(http.StatusBadRequest, "BadDeviceToken")
		default:
			a := arrival{token: token, header: r.Header}
			_ = json.NewDecoder(r.Body).Decode(&a.body)
			f.arrived <- a
		}
	}))
	return f
}

func isSigned(pass string, key *ecdsa.PublicKey) bool {
	parts := strings.Split(strings.TrimPrefix(pass, "bearer "), ".")
	if len(parts) != 3 {
		return false
	}
	claims, _ := base64.RawURLEncoding.DecodeString(parts[1])
	signature, _ := base64.RawURLEncoding.DecodeString(parts[2])
	sum := sha256.Sum256([]byte(parts[0] + "." + parts[1]))
	return len(signature) == 64 && strings.Contains(string(claims), `"iss":"TEAM"`) &&
		ecdsa.Verify(key, sum[:], new(big.Int).SetBytes(signature[:32]), new(big.Int).SetBytes(signature[32:]))
}

// start runs the plugin with Ada signed in on two phones, one of which has
// not said so.
func start(t *testing.T) (*Plugin, *server, *fakeApple) {
	t.Helper()
	key, text := newKey(t)
	fake := startApple(t, &key.PublicKey)
	fake.EnableHTTP2 = true
	fake.StartTLS()
	t.Cleanup(fake.Close)
	t.Setenv("MATTY_APNS_URL", fake.URL)
	api := &server{
		settings: settings{AppleKey: text, AppleKeyID: "KEY", AppleTeamID: " TEAM\n", AppID: "app"},
		stored:   map[string][]byte{},
		sessions: map[string]*model.Session{
			"phone":  {UserId: ada},
			"tablet": {UserId: ada},
			"bea":    {UserId: bea},
		},
	}
	p := &Plugin{}
	p.SetAPI(api)
	apple, err := newApple(api.settings)
	if err != nil {
		t.Fatal(err)
	}
	apple.client.Transport.(*http.Transport).TLSClientConfig = fake.Client().Transport.(*http.Transport).TLSClientConfig
	apple.pause = time.Millisecond
	p.apple = apple
	if err := p.OnActivate(); err != nil {
		t.Fatal(err)
	}
	t.Cleanup(func() { _ = p.OnDeactivate() })
	return p, api, fake
}

func call(p *Plugin, user, session, method, path, body string) (int, string) {
	r := httptest.NewRequest(method, path, strings.NewReader(body))
	if user != "" {
		r.Header.Set("Mattermost-User-Id", user)
	}
	w := httptest.NewRecorder()
	p.ServeHTTP(&plugin.Context{SessionId: session}, w, r)
	return w.Code, strings.TrimSpace(w.Body.String())
}

func addPhone(t *testing.T, p *Plugin, user, session, token string) {
	t.Helper()
	status, said := call(p, user, session, "PUT", "/api/v1/device",
		`{"token":"`+token+`","sandbox":true,"account":"`+session+`-account","session":"another","added":1}`)
	if status != http.StatusOK {
		t.Fatal(status, said)
	}
}

func next(t *testing.T, fake *fakeApple) arrival {
	t.Helper()
	select {
	case a := <-fake.arrived:
		return a
	case <-time.After(5 * time.Second):
		t.Fatal("nothing arrived")
		return arrival{}
	}
}

func same(t *testing.T, got any, want string) {
	t.Helper()
	text, err := json.Marshal(got)
	if err != nil {
		t.Fatal(err)
	}
	var wanted any
	if err := json.Unmarshal([]byte(want), &wanted); err != nil {
		t.Fatal(err)
	}
	if sorted, _ := json.Marshal(wanted); !bytes.Equal(text, sorted) {
		t.Fatalf("got  %s\nwant %s", text, sorted)
	}
}

func message(text string) *model.PushNotification {
	return &model.PushNotification{
		Type: model.PushTypeMessage, ChannelName: "Hiring", Message: text,
		ChannelId: "hiring", PostId: "post", RootId: "root", IsCRTEnabled: true, Badge: 3,
	}
}

func TestAMessageArrives(t *testing.T) {
	p, _, fake := start(t)
	addPhone(t, p, ada, "phone", one)
	addPhone(t, p, bea, "bea", two)
	push := message("@cyd: Shall we call them? :tada: <3")
	if changed, reason := p.NotificationWillBePushed(push, ada); changed != nil || reason != "" {
		t.Fatal("the official app's own is not left alone")
	}
	got := next(t, fake)
	same(t, got.body, `{
		"aps": {
			"alert": {"title": "Hiring", "body": "@cyd: Shall we call them? 🎉 <3"},
			"sound": "default", "badge": 3, "thread-id": "root"
		},
		"matty": {"account": "phone-account", "channel": "hiring", "root": "root", "post": "post"}
	}`)
	if got.token != one || got.header.Get("apns-topic") != "app" || got.header.Get("apns-priority") != "10" {
		t.Fatal(got.token, got.header)
	}
	if id := got.header.Get("apns-collapse-id"); len(id) != 32 {
		t.Fatal(id)
	}

	// Without collapsed threads a reply is in its channel.
	push = message(strings.Repeat("ж", 600))
	push.IsCRTEnabled = false
	p.NotificationWillBePushed(push, ada)
	got = next(t, fake)
	aps := got.body["aps"].(map[string]any)
	text := aps["alert"].(map[string]any)["body"].(string)
	if len([]rune(text)) != 500 || !strings.HasSuffix(text, "ж…") {
		t.Fatal(text)
	}
	if aps["thread-id"] != "hiring" || got.body["matty"].(map[string]any)["root"] != "" {
		t.Fatal(got.body)
	}
	// Nobody else's phone heard of it.
	if len(fake.arrived) > 0 {
		t.Fatal(<-fake.arrived)
	}
}

func TestReadElsewhere(t *testing.T) {
	p, _, fake := start(t)
	addPhone(t, p, ada, "phone", one)
	for i, push := range []*model.PushNotification{
		{Type: model.PushTypeClear, ChannelId: "hiring", RootId: "root", IsCRTEnabled: true},
		{Type: model.PushTypeUpdateBadge, Sound: "none", Badge: 2},
	} {
		p.NotificationWillBePushed(push, ada)
		got := next(t, fake)
		same(t, got.body, []string{
			`{"aps": {"badge": 0, "content-available": 1},
			  "matty": {"account": "phone-account", "channel": "hiring", "root": "root", "read": true}}`,
			`{"aps": {"badge": 2}, "matty": {"account": "phone-account"}}`,
		}[i])
		if got.header.Get("apns-priority") != "5" {
			t.Fatal(got.header)
		}
	}
	// What is not for this app.
	p.NotificationWillBePushed(&model.PushNotification{Type: model.PushTypeSession}, ada)
	call := message("Cyd is calling")
	call.Transport = model.PushTransportVoIP
	p.NotificationWillBePushed(call, ada)
	p.NotificationWillBePushed(message("Last"), ada)
	if got := next(t, fake); got.body["aps"].(map[string]any)["alert"].(map[string]any)["body"] != "Last" {
		t.Fatal(got.body)
	}
}

func TestSignedOut(t *testing.T) {
	p, api, fake := start(t)
	addPhone(t, p, ada, "phone", one)
	addPhone(t, p, ada, "tablet", two)
	api.end("phone")
	p.NotificationWillBePushed(message("Hi"), ada)
	if got := next(t, fake); got.token != two {
		t.Fatal(got.token)
	}
	// An ended session's phone is not forgotten at once: this copy of the
	// server's database may only not have it yet.
	if devices, _, _ := p.devices(ada); len(devices) != 2 {
		t.Fatal(devices)
	}
	err := p.change(ada, func(d device) bool { return d.Session == "phone" },
		&device{Token: one, Account: "a", Session: "phone", Added: model.GetMillis() - 2*hour})
	if err != nil {
		t.Fatal(err)
	}
	// Neither an expired session nor someone else's counts.
	api.mu.Lock()
	api.sessions["tablet"] = &model.Session{UserId: ada, ExpiresAt: 1}
	api.sessions["phone"] = &model.Session{UserId: bea}
	api.mu.Unlock()
	p.deliver(t.Context(), job{ada, message("Hi")})
	if len(fake.arrived) > 0 {
		t.Fatal("sent to someone who left")
	}
	if devices, _, _ := p.devices(ada); len(devices) != 1 || devices[0].Session != "tablet" {
		t.Fatal(devices)
	}
}

func TestDevicesAreReplaced(t *testing.T) {
	p, api, _ := start(t)
	addPhone(t, p, ada, "phone", one)
	// The same session with a new name for the phone, and the same phone in a
	// new session.
	addPhone(t, p, ada, "phone", two)
	addPhone(t, p, ada, "tablet", two)
	devices, _, _ := p.devices(ada)
	if len(devices) != 1 || devices[0].Session != "tablet" || devices[0].Token != two || devices[0].isOld() {
		t.Fatal(devices)
	}
	// Both of two at the same time stay.
	api.meanwhile = func() { addPhone(t, p, ada, "phone", one) }
	addPhone(t, p, ada, "tablet", two)
	devices, _, _ = p.devices(ada)
	if len(devices) != 2 {
		t.Fatal(devices)
	}
	if err := p.forget(ada, devices); err != nil || len(api.stored) != 0 {
		t.Fatal(err, api.stored)
	}
}

func TestApplesAnswers(t *testing.T) {
	p, api, fake := start(t)
	addPhone(t, p, ada, "phone", one)
	// Busy, and then not.
	fake.refuse(refusal{503, "ServiceUnavailable"}, refusal{429, "TooManyRequests"})
	p.deliver(t.Context(), job{ada, message("Hi")})
	next(t, fake)
	// A pass that is over is made again, once.
	pass, _ := p.apple.authorization("")
	fake.refuse(refusal{403, "ExpiredProviderToken"})
	p.deliver(t.Context(), job{ada, message("Hi")})
	if got := next(t, fake); got.header.Get("authorization") == pass {
		t.Fatal("the same pass")
	}
	if len(api.warnings) > 0 {
		t.Fatal(api.warnings)
	}
	fake.refuse(refusal{403, "ExpiredProviderToken"}, refusal{403, "ExpiredProviderToken"})
	p.deliver(t.Context(), job{ada, message("Hi")})
	if len(api.warnings) != 1 || len(fake.arrived) > 0 {
		t.Fatal(api.warnings)
	}
	// The app was deleted.
	fake.refuse(refusal{410, "Unregistered"})
	p.deliver(t.Context(), job{ada, message("Hi")})
	if len(api.stored) != 0 {
		t.Fatal(api.stored)
	}
	addPhone(t, p, ada, "phone", one)
	fake.refuse(refusal{410, "ExpiredToken"})
	p.deliver(t.Context(), job{ada, message("Hi")})
	if len(api.stored) != 0 {
		t.Fatal(api.stored)
	}
	// A warning says nothing about whose phone it was.
	addPhone(t, p, ada, "phone", one)
	fake.Close()
	p.deliver(t.Context(), job{ada, message("Hi")})
	if len(api.warnings) != 2 || strings.Contains(api.warnings[1], one) {
		t.Fatal(api.warnings)
	}
}

func TestTheWrongAppID(t *testing.T) {
	p, api, fake := start(t)
	addPhone(t, p, ada, "phone", one)
	other := refusal{400, "DeviceTokenNotForTopic"}
	fake.refuse(other)
	p.deliver(t.Context(), job{ada, message("Hi")})
	if devices, _, _ := p.devices(ada); len(devices) != 1 {
		t.Fatal("an admin's mistake made the plugin forget a phone")
	}
	if len(api.warnings) != 1 || !strings.Contains(api.warnings[0], other.reason) {
		t.Fatal(api.warnings)
	}
	// Once a phone took one the app ID is right, and the other phone has
	// another app.
	p.deliver(t.Context(), job{ada, message("Hi")})
	next(t, fake)
	fake.refuse(other)
	p.deliver(t.Context(), job{ada, message("Hi")})
	if len(api.stored) != 0 {
		t.Fatal(api.stored)
	}
}

func TestRequests(t *testing.T) {
	p, api, _ := start(t)
	device := func(token, account string) string {
		return `{"token":"` + token + `","sandbox":false,"account":"` + account + `"}`
	}
	for _, c := range []struct {
		user, session, method, path, body string
		want                              int
	}{
		{"", "", "GET", "/api/v1/status", "", 401},
		{"", "phone", "PUT", "/api/v1/device", device(one, "a"), 401},
		{ada, "", "PUT", "/api/v1/device", device(one, "a"), 401},
		{ada, "phone", "PUT", "/api/v1/device", device("../../evil", "a"), 400},
		{ada, "phone", "PUT", "/api/v1/device", device(one, ""), 400},
		{ada, "phone", "PUT", "/api/v1/device", device(one, strings.Repeat("a", 5000)), 400},
		{ada, "phone", "PUT", "/api/v1/device", "", 400},
		{ada, "phone", "GET", "/api/v1/device", "", 404},
		{ada, "phone", "GET", "/", "", 404},
	} {
		if got, said := call(p, c.user, c.session, c.method, c.path, c.body); got != c.want {
			t.Errorf("%s %s: %d %s", c.method, c.path, got, said)
		}
	}
	if len(api.stored) != 0 {
		t.Fatal(api.stored)
	}
	if _, said := call(p, ada, "phone", "GET", "/api/v1/status", ""); said != `{"ready":true}` {
		t.Fatal(said)
	}
	// Only an admin hears what is wrong.
	api.admin, p.problem = bea, "no key"
	if _, said := call(p, ada, "phone", "GET", "/api/v1/status", ""); said != `{"ready":false}` {
		t.Fatal(said)
	}
	if _, said := call(p, bea, "bea", "GET", "/api/v1/status", ""); said != `{"problem":"no key","ready":false}` {
		t.Fatal(said)
	}
}

func TestSettings(t *testing.T) {
	key, text := newKey(t)
	fake := startApple(t, &key.PublicKey)
	fake.Start()
	t.Cleanup(fake.Close)
	t.Setenv("MATTY_APNS_URL", fake.URL)
	good := settings{AppleKey: text, AppleKeyID: "KEY", AppleTeamID: "TEAM", AppID: "app", RelayOff: true}
	api := &server{settings: settings{AppleKeyID: "KEY", AppID: "app", RelayOff: true}, admin: ada}
	p := &Plugin{}
	p.SetAPI(api)
	t.Cleanup(func() { _ = p.OnDeactivate() })
	became := func(want string) {
		t.Helper()
		if err := p.OnConfigurationChange(); err != nil {
			t.Fatal(err)
		}
		var problem string
		for range 500 {
			p.mu.Lock()
			problem = p.problem
			p.mu.Unlock()
			if problem == want || want != "" && strings.Contains(problem, want) {
				return
			}
			time.Sleep(10 * time.Millisecond)
		}
		t.Fatalf("%q, not %q", problem, want)
	}
	became("missing in the plugin's settings")
	// Any other change to the server's settings does not try again.
	became("missing in the plugin's settings")
	if len(api.warnings) != 1 {
		t.Fatal(api.warnings)
	}
	api.settings = good
	became("")
	api.settings.AppleTeamID = "OTHER"
	became("does not accept the key")
	api.settings = good
	api.settings.AppleKey = "a password"
	became("not what is in a .p8 file")
	// Pasted into one line.
	api.settings.AppleKey = strings.ReplaceAll(text, "\n", " ")
	became("")
	if slices.ContainsFunc(api.warnings, func(w string) bool { return strings.Contains(w, "PRIVATE") }) {
		t.Fatal(api.warnings)
	}
	// Without a key of its own a server is not wrong, it only has the relay.
	api.settings = settings{AppID: "app", RelayOff: true}
	became("")
	if ways := p.current(); ways.apple != nil || ways.relay != nil {
		t.Fatal(ways)
	}
}
