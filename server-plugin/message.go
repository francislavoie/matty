package main

import (
	"cmp"
	"crypto/sha256"
	"encoding/hex"

	"github.com/kyokomi/emoji/v2"
	"github.com/mattermost/mattermost/server/public/model"
)

func init() {
	// Otherwise it puts a space after each.
	emoji.ReplacePadding = ""
}

// notification is what Apple gets for one iPhone.
type notification struct {
	token   string
	sandbox bool
	// Apple shows only the last one with the same id.
	id string
	// Someone should hear of it now.
	urgent bool
	body   map[string]any
}

// note is what the server wants a user's phones to know.
type note struct {
	// A message, that a conversation was read elsewhere, or only how many
	// wait.
	kind    string
	channel string
	// Empty unless the message shows in a thread of its own.
	root, post string
	// The message an answer goes under.
	reply       string
	title, body string
	sound       bool
	// Below zero when the server does not say.
	badge int
}

const (
	noteMessage = "message"
	noteClear   = "clear"
	noteBadge   = "badge"
)

// read takes what counts from the server's notification, or says that there
// is nothing for a phone. docs/notifications.md describes what goes out.
func read(push *model.PushNotification) (note, bool) {
	n := note{channel: push.ChannelId, badge: push.Badge}
	if push.Transport != model.PushTransportStandard {
		return n, false
	}
	// Without collapsed threads a reply shows in its channel.
	if push.IsCRTEnabled {
		n.root = push.RootId
	}
	switch push.Type {
	case model.PushTypeMessage:
		n.kind = noteMessage
		n.post = push.PostId
		n.reply = cmp.Or(push.RootId, push.PostId)
		n.title = cut(push.ChannelName, 100)
		n.body = cut(emoji.Sprint(push.Message), 500)
		n.sound = push.Sound != model.PushSoundNone
	case model.PushTypeClear:
		n.kind = noteClear
	case model.PushTypeUpdateBadge:
		n.kind = noteBadge
		n.channel, n.root = "", ""
	default:
		return n, false
	}
	return n, true
}

// id is the same for a message however often it is sent to a phone. Two
// people can share a phone, and each gets their own.
func (n note) id(to device) string {
	if n.kind != noteMessage || n.post == "" {
		return ""
	}
	sum := sha256.Sum256([]byte(to.Session + n.post))
	return hex.EncodeToString(sum[:16])
}

// plain is the note as Apple shows it, for an app that the admin's own key
// sends to.
func (n note) plain(to device) notification {
	aps := map[string]any{}
	about := map[string]any{"account": to.Account}
	if n.badge >= 0 {
		aps["badge"] = n.badge
	}
	switch n.kind {
	case noteMessage:
		alert := map[string]any{"body": n.body}
		if n.title != "" {
			alert["title"] = n.title
		}
		aps["alert"] = alert
		if n.sound {
			aps["sound"] = "default"
		}
		aps["thread-id"] = cmp.Or(n.root, n.channel)
		about["channel"] = n.channel
		about["root"] = n.root
		about["post"] = n.post
	case noteClear:
		aps["content-available"] = 1
		about["read"] = true
		about["channel"] = n.channel
		about["root"] = n.root
	}
	return notification{
		token:   to.Token,
		sandbox: to.Sandbox,
		id:      n.id(to),
		urgent:  n.kind == noteMessage,
		body:    map[string]any{"aps": aps, "matty": about},
	}
}

// cut keeps a text within what an iPhone shows, and Apple's 4 KB.
func cut(text string, most int) string {
	letters := []rune(text)
	if len(letters) <= most {
		return text
	}
	return string(letters[:most-1]) + "…"
}
