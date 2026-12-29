// Matty's plugin for the Mattermost server. It sends the notifications the
// server decides on to the phones that have Matty, as docs/notifications.md
// describes: to iPhones with the admin's own key from Apple, and to the apps
// from the stores through Karya Labs' relay, sealed so that only the phone can
// read them.
package main

import (
	"context"
	"encoding/json"
	"hash/fnv"
	"net/http"
	"regexp"
	"strings"
	"sync"
	"time"

	"github.com/mattermost/mattermost/server/public/model"
	"github.com/mattermost/mattermost/server/public/plugin"
)

const (
	// Each user's notifications go through one of these lines, so that they
	// arrive in order.
	lines      = 8
	lineLength = 500
)

type job struct {
	user string
	push *model.PushNotification
}

type settings struct {
	AppleKey    string
	AppleKeyID  string
	AppleTeamID string
	AppID       string
	// Off is the default, as a server only tells a plugin what an admin saved.
	RelayOff bool
	RelayURL string
}

// Plugin is what the Mattermost server talks to.
type Plugin struct {
	plugin.MattermostPlugin

	lines   [lines]chan job
	stop    context.CancelFunc
	running sync.WaitGroup

	mu         sync.Mutex
	configured bool
	settings   settings
	// Nil without a key of the admin's own.
	apple *apple
	// Why that key sends nothing, or empty.
	problem string
	// Nil when it is turned off.
	relay *relay
	// Why the relay sends nothing, or empty.
	relayProblem string
	stopAsking   context.CancelFunc
}

func main() {
	plugin.ClientMain(&Plugin{})
}

// OnActivate starts the work.
func (p *Plugin) OnActivate() error {
	ctx, stop := context.WithCancel(context.Background())
	p.stop = stop
	for i := range p.lines {
		line := make(chan job, lineLength)
		p.lines[i] = line
		p.running.Go(func() {
			for {
				select {
				case <-ctx.Done():
					return
				case job := <-line:
					p.deliver(ctx, job)
				}
			}
		})
	}
	return nil
}

// OnDeactivate ends it. What was not sent yet is dropped.
func (p *Plugin) OnDeactivate() error {
	p.mu.Lock()
	if p.stopAsking != nil {
		p.stopAsking()
	}
	p.mu.Unlock()
	if p.stop != nil {
		p.stop()
	}
	p.running.Wait()
	return nil
}

// OnConfigurationChange takes the settings and tries them with Apple. The
// server calls it once before OnActivate, and then whenever any of the
// server's settings changes.
func (p *Plugin) OnConfigurationChange() error {
	var next settings
	if err := p.API.LoadPluginConfiguration(&next); err != nil {
		return err
	}
	p.mu.Lock()
	defer p.mu.Unlock()
	if p.configured && next == p.settings {
		return nil
	}
	p.configured = true
	if p.stopAsking != nil {
		p.stopAsking()
	}
	p.settings = next
	ctx, stop := context.WithCancel(context.Background())
	p.stopAsking = stop
	p.relay, p.relayProblem = nil, ""
	if !next.RelayOff {
		p.relay = newRelay(next.RelayURL)
		p.relayProblem = "the relay has not answered yet"
		go p.askRelay(ctx, p.relay)
	}
	p.apple, p.problem = nil, ""
	if !next.hasOwnKey() {
		return nil
	}
	apple, err := newApple(next)
	if err != nil {
		p.problem = err.Error()
		p.API.LogWarn("Matty cannot send notifications with the server's own key", "reason", p.problem)
		return nil
	}
	p.apple = apple
	p.problem = "Apple has not answered yet"
	go p.ask(ctx, apple)
	return nil
}

// hasOwnKey is whether an admin entered anything of a key from Apple.
func (s settings) hasOwnKey() bool {
	return strings.TrimSpace(s.AppleKey+s.AppleKeyID+s.AppleTeamID) != ""
}

// ask tries the settings with Apple until they work.
func (p *Plugin) ask(ctx context.Context, apple *apple) {
	for wait := 10 * time.Second; ; wait = min(2*wait, 10*time.Minute) {
		err := apple.try(ctx)
		p.mu.Lock()
		if ctx.Err() != nil {
			p.mu.Unlock()
			return
		}
		p.problem = ""
		if err != nil {
			p.problem = err.Error()
		}
		p.mu.Unlock()
		if err == nil {
			p.API.LogInfo("Matty can send notifications to iPhones")
			return
		}
		p.API.LogWarn("Matty cannot send notifications", "reason", err.Error())
		select {
		case <-ctx.Done():
			return
		case <-time.After(wait):
		}
	}
}

// askRelay asks the relay which phones it reaches, again and again, as that
// can change.
func (p *Plugin) askRelay(ctx context.Context, relay *relay) {
	for wait := 10 * time.Second; ; wait = min(2*wait, 10*time.Minute) {
		err := relay.try(ctx)
		p.mu.Lock()
		if ctx.Err() != nil {
			p.mu.Unlock()
			return
		}
		was := p.relayProblem
		p.relayProblem = ""
		if err != nil {
			p.relayProblem = err.Error()
		}
		p.mu.Unlock()
		switch {
		case err != nil:
			p.API.LogWarn("Matty cannot send notifications through the relay", "reason", err.Error())
		case was != "":
			p.API.LogInfo("Matty can send notifications through the relay")
		}
		if err == nil {
			wait = time.Hour
		}
		select {
		case <-ctx.Done():
			return
		case <-time.After(wait):
		}
	}
}

// way is how a device gets its notifications.
type way int

const (
	noWay way = iota
	// With the admin's own key, straight to Apple.
	direct
	// Sealed, through the relay.
	relayed
)

// ways is what can send now.
type ways struct {
	apple *apple
	relay *relay
	// Whether each of them works, as far as is known.
	appleWorks, relayWorks bool
}

func (p *Plugin) current() ways {
	p.mu.Lock()
	defer p.mu.Unlock()
	return ways{p.apple, p.relay, p.apple != nil && p.problem == "", p.relay != nil && p.relayProblem == ""}
}

// of picks the way for a device. An app the admin signed gets it straight
// from Apple, and any other app can only be reached through the relay.
func (w ways) of(d device) way {
	isOwn := w.apple != nil && d.Platform != platformAndroid && (d.App == "" || d.App == w.apple.app)
	switch {
	case isOwn:
		return direct
	case w.relay != nil && d.Key != "":
		return relayed
	}
	return noWay
}

// ready is whether a device would get notifications now.
func (w ways) ready(d device) bool {
	switch w.of(d) {
	case direct:
		return w.appleWorks
	case relayed:
		return w.relayWorks && w.relay.reaches(d.Platform)
	}
	return false
}

// NotificationWillBePushed hears of each notification before the server sends
// it to the official apps, and lets it go on unchanged.
func (p *Plugin) NotificationWillBePushed(push *model.PushNotification, user string) (*model.PushNotification, string) {
	hash := fnv.New32a()
	_, _ = hash.Write([]byte(user))
	select {
	case p.lines[hash.Sum32()%lines] <- job{user, push}:
	default:
		// The official apps' notifications wait for this one to return.
		p.API.LogWarn("Matty dropped a notification, too many are waiting to be sent")
	}
	return nil, ""
}

// deliver sends a notification to each phone of the user.
func (p *Plugin) deliver(ctx context.Context, job job) {
	ways := p.current()
	if ways.apple == nil && ways.relay == nil {
		return
	}
	note, ok := read(job.push)
	if !ok {
		return
	}
	devices, _, err := p.devices(job.user)
	if err != nil {
		p.API.LogError("Matty could not read a user's phones", "error", err.Error())
		return
	}
	var over []device
	for _, device := range devices {
		if ctx.Err() != nil {
			return
		}
		if !p.isSignedIn(job.user, device) {
			if device.isOld() {
				over = append(over, device)
			}
			continue
		}
		switch ways.of(device) {
		case direct:
			err = ways.apple.send(ctx, note.plain(device))
		case relayed:
			var sealed sealed
			if sealed, err = note.seal(device); err == nil {
				err = ways.relay.send(ctx, sealed)
			}
		default:
			continue
		}
		switch err {
		case nil:
		case errGone:
			over = append(over, device)
		default:
			p.API.LogWarn("Matty could not send a notification", "error", err.Error())
		}
	}
	if len(over) > 0 {
		if err := p.forget(job.user, over); err != nil {
			p.API.LogError("Matty could not remove a user's phone", "error", err.Error())
		}
	}
}

// isSignedIn asks the server whether the device's session goes on.
func (p *Plugin) isSignedIn(user string, device device) bool {
	session, err := p.API.GetSession(device.Session)
	return err == nil && session != nil && session.UserId == user && !session.IsExpired()
}

// What Apple and Google call an app on a phone.
var tokens = map[string]*regexp.Regexp{
	"":              regexp.MustCompile(`^[0-9a-fA-F]{64,200}$`),
	platformApple:   regexp.MustCompile(`^[0-9a-fA-F]{64,200}$`),
	platformAndroid: regexp.MustCompile(`^[A-Za-z0-9_:-]{32,512}$`),
}

// ServeHTTP answers the app, under /plugins/dev.karyalabs.matty/. The server
// sets the user's id, after checking the session.
func (p *Plugin) ServeHTTP(c *plugin.Context, w http.ResponseWriter, r *http.Request) {
	user := r.Header.Get("Mattermost-User-Id")
	if user == "" || c.SessionId == "" {
		answer(w, http.StatusUnauthorized, map[string]any{"message": "Not signed in."})
		return
	}
	switch r.Method + " " + r.URL.Path {
	case "GET /api/v1/status":
		// An app says what it is, and hears whether it would get any. An
		// admin's browser says nothing, and hears whether anyone would.
		ways, query := p.current(), r.URL.Query()
		asking := device{Platform: query.Get("platform"), App: query.Get("app")}
		ready := ways.appleWorks || ways.relayWorks
		if asking.App != "" {
			// It will have a key by the time it is kept.
			asking.Key = "yes"
			ready = ways.ready(asking)
		}
		status := map[string]any{"ready": ready}
		if p.API.HasPermissionTo(user, model.PermissionManageSystem) {
			p.mu.Lock()
			problem, relayProblem := p.problem, p.relayProblem
			p.mu.Unlock()
			if problem != "" {
				status["problem"] = problem
			}
			if relayProblem != "" {
				status["relay_problem"] = relayProblem
			}
		}
		answer(w, http.StatusOK, status)
	case "PUT /api/v1/device":
		var device device
		body := http.MaxBytesReader(w, r.Body, 4096)
		if json.NewDecoder(body).Decode(&device) != nil || !device.isGood() {
			answer(w, http.StatusBadRequest, map[string]any{"message": "Not a device."})
			return
		}
		device.Session, device.Added = c.SessionId, model.GetMillis()
		if err := p.keep(user, device); err != nil {
			p.API.LogError("Matty could not keep a user's phone", "error", err.Error())
			answer(w, http.StatusInternalServerError, map[string]any{"message": "Could not keep the device."})
			return
		}
		answer(w, http.StatusOK, map[string]any{"status": "OK"})
	default:
		answer(w, http.StatusNotFound, map[string]any{"message": "Not found."})
	}
}

func answer(w http.ResponseWriter, status int, body map[string]any) {
	w.Header().Set("Content-Type", "application/json")
	w.WriteHeader(status)
	_ = json.NewEncoder(w).Encode(body)
}
