//! Whether a muted user is talking, from how loud their microphone is. Only
//! loudness is looked at, on this computer: no sound is kept or sent.
//!
//! libwebrtc counts the peak of every tenth of a second, and lets it fall by
//! 12 dB a tenth. So a click lasts for up to three looks, the last ones much
//! fainter, and typing sounds as long as a sentence: loudness alone cannot
//! tell them apart, and the app leaves out what it hears as keys are pressed.

use std::time::Duration;

/// How often to look.
pub(crate) const LOOK: Duration = Duration::from_millis(200);

/// Looks in a row that make it talking: a sound of about half a second. A
/// cough fills three.
const LOOKS: u32 = 4;

/// The power of a sound as loud as a voice near the microphone, with 1 the
/// loudest there is: 40 dB below that.
const VOICE: f64 = 1e-4;

/// How much louder than the room a voice is: 10 dB.
const OVER_ROOM: f64 = 10.0;

/// A look this much fainter than the one before is the end of a sound: 12 dB.
const FADES: f64 = 0.063;

/// How fast a room that got louder is taken as the new normal, per look.
const ROOM_RISES: f64 = 1.1;

/// A room is never quieter than this, so that one with no noise at all still
/// learns of a new one.
const SILENCE: f64 = 1e-8;

/// Sound so far in a connection, as libwebrtc counts it: a power times the
/// seconds it lasted.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Loudness {
    /// The user's microphone, muted or not.
    pub(crate) microphone: f64,
    /// How long the microphone has been listened to, in seconds.
    pub(crate) seconds: f64,
    /// Everyone else, as this computer plays them.
    pub(crate) others: f64,
}

/// Notices talking.
#[derive(Debug, Default)]
pub(crate) struct Speech {
    last: Option<Loudness>,
    /// The microphone's power at the last look.
    before: f64,
    /// The power of the room without a voice; it falls at once and rises
    /// slowly, so a fan is the room and a sentence is not.
    room: Option<f64>,
    looks: u32,
}

impl Speech {
    /// Takes a look; `true` once the user has been talking for a while, and
    /// then not before as long again.
    pub(crate) fn hear(&mut self, now: Loudness) -> bool {
        let Some(last) = self.last.replace(now) else {
            return false;
        };
        let seconds = now.seconds - last.seconds;
        if seconds <= 0.0 {
            // No sound came, or the connection is a new one.
            self.looks = 0;
            return false;
        }
        let power = |now: f64, last: f64| ((now - last) / seconds).max(0.0);
        let microphone = power(now.microphone, last.microphone);
        let fades = microphone < std::mem::replace(&mut self.before, microphone) * FADES;
        let room = self.room.map_or(microphone, |room| room * ROOM_RISES);
        let room = room.min(microphone).max(SILENCE);
        self.room = Some(room);
        // Speakers reach the microphone, and what they play is not the user.
        let others = power(now.others, last.others) >= VOICE;
        if fades || others || microphone < VOICE || microphone < room * OVER_ROOM {
            self.looks = 0;
            return false;
        }
        self.looks += 1;
        if self.looks < LOOKS {
            return false;
        }
        self.looks = 0;
        true
    }

    /// Nobody looks for a while. The room stays known.
    pub(crate) fn pause(&mut self) {
        self.last = None;
        self.before = 0.0;
        self.looks = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Listener {
        speech: Speech,
        now: Loudness,
    }

    impl Listener {
        /// A look at sounds this loud in dB: the microphone and the others.
        fn look(&mut self, microphone: f64, others: f64) -> bool {
            if self.speech.last.is_none() {
                self.speech.hear(self.now);
            }
            self.now.seconds += 0.2;
            self.now.microphone += 0.2 * 10f64.powf(microphone / 10.0);
            self.now.others += 0.2 * 10f64.powf(others / 10.0);
            self.speech.hear(self.now)
        }

        fn hears(&mut self, looks: &[f64]) -> bool {
            let heard: Vec<bool> = looks.iter().map(|look| self.look(*look, -120.0)).collect();
            heard.contains(&true)
        }
    }

    const ROOM: [f64; 5] = [-48.3, -48.0, -48.7, -47.6, -48.2];

    // What libwebrtc made of sounds played into a null microphone.
    const VOICE: [f64; 5] = [-24.9, -18.9, -25.0, -18.9, -29.1];
    const QUIET_VOICE: [f64; 6] = [-38.0, -30.9, -34.6, -31.0, -34.6, -31.2];
    const CLICKS: [f64; 12] = [
        -2.7, -16.1, -40.1, -47.5, -8.7, -0.6, -16.1, -39.9, -48.8, -10.4, -3.6, -27.6,
    ];
    const COUGH: [f64; 6] = [-12.3, -1.3, -0.5, -15.7, -39.8, -48.3];

    #[test]
    fn a_voice_is_talking_and_clicks_and_coughs_are_not() {
        for (sound, talking) in [
            (&VOICE[..], true),
            (&QUIET_VOICE[..], true),
            (&CLICKS[..], false),
            (&COUGH[..], false),
            // Someone in the next room.
            (&[-43.0; 10][..], false),
        ] {
            let mut listener = Listener::default();
            assert!(!listener.hears(&ROOM));
            assert_eq!(listener.hears(sound), talking, "{sound:?}");
            assert!(!listener.hears(&ROOM));
        }
    }

    #[test]
    fn a_loud_room_is_not_but_a_voice_over_it_is() {
        let fan = [-38.0; 100];
        assert!(!Listener::default().hears(&fan));
        let mut listener = Listener::default();
        listener.hears(&fan);
        assert!(listener.hears(&VOICE));
        // One that starts in silence is taken for a voice, but not for long.
        let mut listener = Listener::default();
        listener.hears(&[-120.0; 5]);
        listener.hears(&fan);
        assert!(!listener.hears(&fan));
    }

    #[test]
    fn everyone_else_through_the_speakers_is_not() {
        let mut listener = Listener::default();
        listener.hears(&ROOM);
        assert!(!VOICE.iter().any(|echo| listener.look(*echo, -20.0)));
        assert!(listener.hears(&VOICE));
    }

    #[test]
    fn a_pause_is_not_a_look_and_keeps_the_room() {
        let mut listener = Listener::default();
        listener.hears(&ROOM);
        assert!(!listener.hears(&VOICE[..3]));
        listener.speech.pause();
        listener.now.microphone += 1.0;
        listener.now.seconds += 30.0;
        assert!(!listener.hears(&VOICE[..3]));
        assert!(listener.hears(&VOICE[3..]));
    }

    #[test]
    fn a_new_connection_starts_over() {
        let mut listener = Listener::default();
        listener.hears(&ROOM);
        listener.hears(&VOICE[..3]);
        listener.now = Loudness::default();
        assert!(!listener.hears(&VOICE[..3]));
    }
}
