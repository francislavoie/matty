//! What the signed-in user can change about themselves. What changed arrives
//! in the next `CoreEvent::Home`, or as said here.

use super::rows::{
    ClearAfter, DisplayChange, MyNotifyChange, PasswordProblem, PasswordRules, Presence, Profile,
    ProfileProblems,
};
use crate::session::{self, session};
use flutter_rust_bridge::frb;
use matty_sync::Request;

/// Shows others whether the user is here. `Busy` can end by itself at
/// `busy_until`, in milliseconds since 1970.
pub fn set_presence(presence: Presence, busy_until: Option<i64>) {
    session().set_presence(presence, busy_until);
}

/// Sets the user's custom status. `emoji` is a Mattermost name, and `until`
/// the moment `clear` means, in milliseconds since 1970. False when the open
/// account is not the one with the key `account`.
#[frb(sync)]
pub fn set_status(
    account: String,
    emoji: String,
    text: String,
    clear: ClearAfter,
    until: Option<i64>,
) -> bool {
    session::act_on(&account, |session| {
        session.set_status(Some((emoji, text, clear, until)));
    })
}

/// Takes the custom status off.
pub fn clear_status() {
    session().set_status(None);
}

/// What is wrong with a profile before it is sent.
#[frb(sync)]
pub fn profile_problems(typed: Profile) -> ProfileProblems {
    session().profile_problems(&typed)
}

/// Changes the user's name and title. `password` is theirs, which a new email
/// address takes. False when the open account is not the
/// one with the key `account`.
#[frb(sync)]
pub fn set_profile(account: String, profile: Profile, password: String) -> bool {
    session::act_on(&account, |session| session.set_profile(profile, password))
}

/// Sets the user's picture from an image file's `bytes` and `name`. False when
/// the open account is not the one with the key `account`.
pub fn set_picture(account: String, bytes: Vec<u8>, name: String) -> bool {
    session::act_on(&account, |session| session.set_picture(Some((bytes, name))))
}

/// Goes back to the picture the server makes. False as for [`set_picture`].
pub fn remove_picture(account: String) -> bool {
    session::act_on(&account, |session| session.set_picture(None))
}

/// Changes what notifies the user.
pub fn change_my_notify(change: MyNotifyChange) {
    session().change_my_notify(change);
}

/// Has the server send the user a test notification, as a direct message from
/// its system bot.
pub fn send_test_notification() {
    session::send(Request::SendTestNotification);
}

/// Shows others the user's time in `zone`, or in their phone's with `None`.
pub fn change_zone(zone: Option<String>) {
    session().change_zone(zone);
}

/// Every time zone there is to pick, sorted.
pub async fn zones() -> Vec<String> {
    matty_model::presence::zones()
}

/// How many bytes the pictures and files take that the phone keeps of the open
/// account. All of them can be loaded again.
pub async fn storage_used() -> i64 {
    session().storage_used()
}

/// Deletes those.
pub async fn free_storage() {
    session().free_storage();
}

/// Changes how the user wants things shown, on their other devices too.
pub fn change_display(change: DisplayChange) {
    session::send(crate::display::command(change));
}

/// What the server asks of a new password.
#[frb(sync)]
pub fn password_rules() -> PasswordRules {
    session().password_rules()
}

/// Why the password cannot be changed to `chosen`, typed again as `again`.
/// `None` also while there is nothing to compare yet.
#[frb(sync)]
pub fn password_problem(current: String, chosen: String, again: String) -> Option<PasswordProblem> {
    session().password_problem(&current, &chosen, &again)
}

/// Changes the user's password, which `CoreEvent::PasswordChanged` answers.
/// False when the open account is not the one with the key `account`.
#[frb(sync)]
pub fn change_password(account: String, current: String, chosen: String) -> bool {
    session::act_on(&account, |session| session.change_password(current, chosen))
}

/// Deactivates the user's account, which `CoreEvent::Deactivated` answers.
/// False as for [`change_password`].
#[frb(sync)]
pub fn deactivate_account(account: String) -> bool {
    session::act_on(&account, |session| session.send(Request::DeactivateAccount))
}

/// Asks where the user is signed in, which `CoreEvent::Devices` answers.
pub fn load_devices() {
    session().load_devices();
}

/// Signs the user out on a device, which `CoreEvent::Devices` answers. On this
/// one it ends as when the server ends the session.
pub fn sign_out_device(id: String) {
    session().sign_out_device(id);
}

/// Asks for a new key for an authenticator app, which `CoreEvent::MfaKey`
/// answers. It counts once `set_mfa` confirms it with a code.
pub fn new_mfa_key() {
    session::send(Request::MfaSecret);
}

/// Turns multi-factor authentication on, with a code from the app that has the
/// new key, or off. `CoreEvent::MfaChanged` answers.
pub fn set_mfa(on: bool, code: String) {
    session::send(Request::SetMfa { activate: on, code });
}

/// Asks for the apps that act for the user, which `CoreEvent::Apps` answers, as
/// it does `deauthorize_app`.
pub fn load_apps() {
    session::send(Request::AuthorizedApps);
}

/// Takes back an app's access to the user's account.
pub fn deauthorize_app(id: String) {
    session::send(Request::DeauthorizeApp { client_id: id });
}

/// Asks for the user's personal access tokens, which `CoreEvent::Tokens`
/// answers, as it does the changes to them.
pub fn load_tokens() {
    session::send(Request::AccessTokens);
}

/// Makes a token. `description` says what it is for.
pub fn create_token(description: String) {
    session::send(Request::CreateAccessToken { description });
}

/// Turns a token on or off.
pub fn set_token_active(id: String, active: bool) {
    session::send(Request::SetAccessTokenActive {
        token_id: id,
        active,
    });
}

/// Deletes a token.
pub fn delete_token(id: String) {
    session::send(Request::RevokeAccessToken { token_id: id });
}
