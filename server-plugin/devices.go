package main

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"slices"
	"time"

	"github.com/mattermost/mattermost/server/public/model"
)

const (
	platformApple   = "apple"
	platformAndroid = "android"
)

// device is a phone that has Matty and is signed in.
type device struct {
	// "apple" or "android". An app from before there were two says nothing,
	// and is on an iPhone.
	Platform string `json:"platform,omitempty"`
	// Which app it is, as Apple and Google know it.
	App string `json:"app,omitempty"`
	// What only this phone and this server know, to seal what goes through
	// the relay: 32 bytes in base64. Empty for an app that cannot open those.
	Key string `json:"key,omitempty"`
	// What Apple or Google calls the app on this phone.
	Token string `json:"token"`
	// Whether that is for Apple's test service, as in development builds.
	Sandbox bool `json:"sandbox"`
	// The app's own name for the account.
	Account string `json:"account"`
	// The session it is signed in with, and when it was kept, in
	// milliseconds since 1970.
	Session string `json:"session"`
	Added   int64  `json:"added"`
}

// isOld is whether the device was kept long enough ago that every copy of the
// server's database knows its session.
func (d device) isOld() bool {
	return time.Since(time.UnixMilli(d.Added)) > time.Hour
}

// isGood is whether an app may have sent it.
func (d device) isGood() bool {
	token := tokens[d.Platform]
	if token == nil || !token.MatchString(d.Token) || d.Account == "" || len(d.Account) > 200 || len(d.App) > 200 {
		return false
	}
	if d.Key == "" {
		// Only Apple shows what is not sealed.
		return d.Platform != platformAndroid
	}
	key, err := base64.StdEncoding.DecodeString(d.Key)
	return err == nil && len(key) == 32
}

func key(user string) string { return "devices-" + user }

// devices are a user's, and what is stored of them.
func (p *Plugin) devices(user string) ([]device, []byte, error) {
	stored, appErr := p.API.KVGet(key(user))
	if appErr != nil {
		return nil, nil, appErr
	}
	if stored == nil {
		return nil, nil, nil
	}
	var devices []device
	err := json.Unmarshal(stored, &devices)
	return devices, stored, err
}

// keep adds a device, in place of an earlier one of its session or its phone.
func (p *Plugin) keep(user string, new device) error {
	return p.change(user, func(old device) bool {
		return old.Session == new.Session || old.Token == new.Token
	}, &new)
}

// forget removes devices, unless they were kept again meanwhile.
func (p *Plugin) forget(user string, over []device) error {
	return p.change(user, func(old device) bool { return slices.Contains(over, old) }, nil)
}

// change removes the devices that isOver picks and adds one. Two phones, or
// two servers of a cluster, can do this at the same time.
func (p *Plugin) change(user string, isOver func(device) bool, add *device) error {
	for range 10 {
		devices, stored, err := p.devices(user)
		if err != nil {
			return err
		}
		devices = slices.DeleteFunc(devices, isOver)
		if add != nil {
			devices = append(devices, *add)
		}
		var done bool
		var appErr *model.AppError
		if len(devices) == 0 {
			if stored == nil {
				return nil
			}
			done, appErr = p.API.KVCompareAndDelete(key(user), stored)
		} else {
			next, err := json.Marshal(devices)
			if err != nil {
				return err
			}
			done, appErr = p.API.KVCompareAndSet(key(user), stored, next)
		}
		if appErr != nil {
			return appErr
		}
		if done {
			return nil
		}
	}
	return errors.New("the user's phones keep changing")
}
