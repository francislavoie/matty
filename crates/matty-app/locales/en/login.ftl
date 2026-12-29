## Sign-in card (login.rs)

login-ldap-username = AD/LDAP username
login-email-or-username = Email or username
login-mfa-wrong = That code is not right. Enter the current code from your authenticator app.
login-mfa-needed = This account needs a multi-factor code. Sign in again.
login-wrong-password = Wrong email, username or password.
login-wrong-password-ldap = Wrong AD/LDAP username or password.
login-token-refused = The server didn't accept that token. Check that you copied all of it and that it is still active.
login-browser-refused = The server didn't accept the browser sign-in. Try again.
login-server-trouble = { $server } is having trouble right now. Try again in a minute.
login-refused = { $server } didn't accept the sign-in. Check the address and try again.
login-unreachable = Can't reach { $server }. Check your connection and try again.
# In a browser: { $origin } is the address of the page Matty runs on.
login-unreachable-web = Can't reach { $server } from this page. Check the address and your connection. If both are fine, the server's admin has to allow { $origin }.
# In a browser, on an https page, for a server address that starts with http://.
login-http-from-https = A browser won't let this page talk to { $server } over http. Enter the server's https:// address.
# The server accepted the name and password but the answer had no session.
login-session-hidden = { $server } accepted the sign-in but sent no session. Try again, or ask the server's admin.
# In a browser: "Token" and "CORS exposed headers" are the setting's names in Mattermost's System Console.
login-session-hidden-web = { $server } accepted the sign-in, but this page isn't allowed to read the session. The server's admin has to add Token to the CORS exposed headers (System Console › Integrations › CORS) and restart the server.
login-address-empty = Enter your server's address, like chat.example.com.
login-address-invalid = That does not look like a server address.
login-address-scheme = The address has to start with https://.
login-password-missing = Enter your email or username and password.
login-code-short = Enter the { $digits }-digit code from your authenticator app.
login-token-missing = Paste a personal access token.
login-add-title = Add a Mattermost server
login-connect-title = Connect to Mattermost
login-address-hint = Enter your server address or paste a Mattermost channel or message link.
# The session on { $server } ended; the card goes straight to its sign-in.
login-signed-out = You were signed out of { $server }. Sign in to continue.
login-address = Server address
login-continue = Continue
# A shared secret some companies ask for in front of their server, before anyone signs in.
login-secret = Authentication secret
login-secret-hint = Your server's administrator gives it out.
login-secret-show = Use an authentication secret
login-secret-needed = This server needs an authentication secret.
login-secret-refused = The server didn't accept this authentication secret. Check it with your server's administrator.
# In a browser, which can't send the secret.
login-secret-web = This server needs an authentication secret, which a browser can't send. Use the Matty desktop app instead.
login-no-server = No server yet?
login-try-demo = Try the demo
login-connect-to = Connect to { $server }
login-recent = RECENT SERVERS
login-change-server = Change server
login-change = Change
login-sign-in-title = Sign in
login-forgot-password = Forgot your password?
login-no-account = Don't have an account?
login-sign-up = Create an account
login-password = Password
login-password-show = Show password
login-password-hide = Hide password
login-sign-in = Sign in
login-continue-with = Continue with { $provider }
login-token-show = Use a personal access token
login-token-hide-toggle = Hide personal access token
login-token-show-toggle = Use a personal access token instead
login-token = Personal access token
login-token-hint = From Profile › Security › Personal access tokens.
login-token-sign-in = Sign in with token
login-method = Sign in with
login-method-ldap = AD/LDAP
login-mfa-title = Enter your code
login-mfa-hint = This account uses multi-factor authentication. Open your authenticator app and enter the code it shows.
login-mfa-code-for = { $digits }-digit code for { $server }
login-mfa-code = Authentication code
login-verify = Verify
login-back-to-sign-in = Back to sign in
login-back = Back
login-signing-in = Signing in…
login-waiting-for = Waiting for { $provider }…
login-browser-cancel = Cancel browser sign-in
login-cancel = Cancel
login-retry-label = Try { $provider } sign-in again
login-retry = Retry
login-browser-failed-title = Browser sign-in did not finish
login-browser-failed-hint = Try again to open a new sign-in page, or cancel to pick another way in.
login-browser-waiting-title = Waiting for your browser…
# Another app, { $app }, opens mattermost:// links, so the browser may hand it the sign-in (#489).
login-scheme-title = { $app } may get this sign-in
login-scheme-hint = { $app } opens mattermost:// links on this computer, so your browser may hand it the sign-in instead of Matty.
login-claim-links = Make Matty open them
login-continue-anyway = Continue anyway
login-use-token = Use a personal access token instead
login-browser-waiting-hint = Finish signing in in the browser window Matty opened. Matty continues on its own when you are done.
login-footer = Matty is a native Mattermost client. Your password goes only to your server.

## Custom terms of service (main_window/terms.rs), as the official client words them

terms-title = Terms of Service
terms-agree = I Agree
terms-disagree = I Disagree
terms-rejected = You must agree to the terms of use before accessing { $site }. Please contact your System Administrator for more details.
# A desktop notification when the server ends the session while Matty is in the background.
session-expired-title = Session expired
session-expired-body = Sign in to keep getting notifications.
