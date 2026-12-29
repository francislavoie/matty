import 'dart:async';
import 'dart:math';

import 'package:flutter/services.dart';
import 'package:flutter_web_auth_2/flutter_web_auth_2.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'accounts.dart';
import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/account.dart' as rust;
import 'welcome.dart';

void _push(BuildContext context, Widget screen) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));

/// Asks for one more server, over the whole screen.
Future<void> openSignIn(BuildContext context) => Navigator.of(
  context,
  rootNavigator: true,
).push(MaterialPageRoute<void>(builder: (_) => const ServerScreen(adding: true)));

/// Asks for the server's address, which a link may have given as [address].
/// [again] is the account whose session ended.
/// When [adding], another account stays open. When [arriving], it takes the
/// place of the splash.
class const ServerScreen({
  super.key,
  final SavedAccount? again,
  final String? address,
  final bool adding = false,
  final bool arriving = false,
}) extends StatefulWidget {
  @override
  State<ServerScreen> createState() => _ServerScreenState();
}

class _ServerScreenState extends State<ServerScreen> with _Asks {
  late final _address = TextEditingController(text: widget.address ?? widget.again?.info.address);
  late final _secret = TextEditingController(text: widget.again?.info.secret);

  final _secretFocus = FocusNode();

  /// A proxy in front of the server at [_address] wants a secret.
  bool _guarded = false;

  /// It did not take the one it was sent.
  bool _wrong = false;

  @override
  void dispose() {
    _address.dispose();
    _secret.dispose();
    _secretFocus.dispose();
    super.dispose();
  }

  Future<void> _continue() => ask(() async {
    final secret = _secret.text.trim();
    _wrong = false;
    final answer = await rust.checkServer(address: _address.text, secret: secret);
    if (!mounted) return;
    switch (answer) {
      case rust.ServerAnswer_NeedsSecret():
        _wrong = _guarded || secret.isNotEmpty;
        problem = switch (secret) {
          _ when !_wrong => null,
          '' => 'Enter the secret.',
          _ => _wrongSecret,
        };
        _guarded = true;
        _secretFocus.requestFocus();
      case rust.ServerAnswer_Found(:final server):
        final core = Core.read(context);
        problem = await core.guard.admit(server.rules, server.host, server.address);
        if (problem == null && mounted) _push(context, SignInScreen(server));
      case rust.ServerAnswer_Failed(:final message):
        problem = message;
    }
  });

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    return _Form(
      title: switch (widget.again) {
        _? => 'Sign in again',
        null when widget.adding => 'Add a server',
        null => 'Connect to Mattermost',
      },
      about: switch (widget.again) {
        _? => 'Your session ended',
        null when widget.address != null => 'The link you opened is on this server',
        null => 'Enter your team’s server address',
      },
      arriving: widget.arriving,
      children: [
        LabeledField(
          label: 'Server address',
          hint: 'chat.example.com',
          controller: _address,
          problem: _wrong ? null : problem,
          autofocus: true,
          keyboard: .url,
          autofill: const [AutofillHints.url],
          action: .go,
          onSubmitted: _continue,
          // A secret is only for the server that asked for it.
          onChanged: (_) {
            _secret.clear();
            if (!_guarded && problem == null) return;
            setState(() {
              _guarded = _wrong = false;
              problem = null;
            });
          },
        ),
        if (_guarded)
          LabeledField(
            label: 'Authentication secret',
            controller: _secret,
            problem: _wrong ? problem : null,
            note: _wrong
                ? null
                : 'This server only lets apps in with a secret. Your administrator has it.',
            hidden: true,
            focus: _secretFocus,
            action: .go,
            onSubmitted: _continue,
          ),
        _Buttons([
          MainButton('Continue', busy: busy, onPressed: _continue),
          if (!widget.adding && core.accounts.all.isEmpty)
            TextButton(
              onPressed: busy ? null : () => ask(() async => problem = await core.openDemo()),
              child: const Text('Try the demo'),
            ),
          if (!widget.adding)
            for (final account in core.accounts.all)
              if (!account.expired)
                TextButton(
                  onPressed: busy ? null : () => core.show(account),
                  child: Text('Go to ${account.exactName}', textAlign: .center),
                ),
        ]),
      ],
    );
  }
}

const _wrongSecret = 'That secret is not right. Check it, or ask your administrator.';

/// Asks for the new secret of the proxy in front of a [server]. Another
/// account may open meanwhile, whose server must not get it.
class const SecretScreen(final rust.AccountInfo server, {super.key}) extends StatefulWidget {
  @override
  State<SecretScreen> createState() => _SecretScreenState();
}

class _SecretScreenState extends State<SecretScreen> with _Asks {
  final _secret = TextEditingController();

  @override
  void dispose() {
    _secret.dispose();
    super.dispose();
  }

  Future<void> _save() => ask(() async {
    final address = widget.server.address;
    final secret = _secret.text.trim();
    final answer = await rust.checkServer(address: address, secret: secret);
    if (!mounted) return;
    switch (answer) {
      case rust.ServerAnswer_Found():
        await Core.read(context).changeSecret(address, secret);
        if (mounted) Navigator.pop(context);
      case rust.ServerAnswer_NeedsSecret():
        problem = secret.isEmpty ? 'Enter the secret.' : _wrongSecret;
      case rust.ServerAnswer_Failed(:final message):
        problem = message;
    }
  });

  @override
  Widget build(BuildContext context) => _Form(
    title: 'Enter the new secret',
    about: widget.server.host,
    children: [
      LabeledField(
        label: 'Authentication secret',
        controller: _secret,
        problem: problem,
        note: problem == null ? 'Your administrator has it.' : null,
        hidden: true,
        autofocus: true,
        action: .go,
        onSubmitted: _save,
      ),
      MainButton('Connect', busy: busy, onPressed: _save),
    ],
  );
}

/// The ways one server lets people sign in.
class const SignInScreen(final rust.ServerInfo server, {super.key}) extends StatefulWidget {
  @override
  State<SignInScreen> createState() => _SignInScreenState();
}

class _SignInScreenState extends State<SignInScreen> with _Asks {
  final _login = TextEditingController();
  final _password = TextEditingController();
  bool _shown = false;
  bool _wrong = false;

  /// The user picked the company's directory.
  bool _picked = false;

  rust.ServerInfo get _server => widget.server;

  /// The password is one of the company's directory.
  bool get _ldap => _server.ldap && (!_server.password || _picked);

  @override
  void dispose() {
    _login.dispose();
    _password.dispose();
    super.dispose();
  }

  Future<rust.SignInAnswer> _signIn(String code) => rust.signIn(
    server: _server,
    ldap: _ldap,
    login: _login.text,
    password: _password.text,
    code: code,
  );

  Future<void> _withPassword() async {
    if (_login.text.trim().isEmpty || _password.text.isEmpty) {
      setState(() => problem = 'Fill in both to sign in.');
      return;
    }
    await _take(() => _signIn(''));
  }

  Future<void> _inBrowser(String id) => _take(() async {
    final started = rust.startBrowser(server: _server, id: id);
    final String opened;
    try {
      opened = await FlutterWebAuth2.authenticate(
        url: started.url,
        callbackUrlScheme: started.scheme,
      );
    } on PlatformException catch (error) {
      if (error.code == 'CANCELED') return null;
      return const .failed(message: 'The sign-in page did not open. Try again.');
    }
    return rust.finishBrowser(server: _server, started: started, opened: opened);
  });

  Future<void> _take(Future<rust.SignInAnswer?> Function() signIn) => ask(() async {
    _wrong = false;
    final answer = await signIn();
    if (!mounted) return;
    switch (answer) {
      case rust.SignInAnswer_Done(:final account):
        TextInput.finishAutofillContext();
        await _enter(context, account);
      case rust.SignInAnswer_NeedsCode():
        _push(context, CodeScreen(_server, onCode: _signIn));
      case rust.SignInAnswer_WrongPassword(:final message):
        _wrong = true;
        problem = message;
      case rust.SignInAnswer_Failed(:final message):
        problem = message;
      case null:
    }
  });

  /// Everything but the password that was asked for.
  Future<void> _otherWays() => showSheet(
    context,
    (context, close) => [
      for (final choice in _server.browser)
        SheetAction(
          LucideIcons.globe,
          'Continue with ${choice.name}',
          onTap: () => close(() => _inBrowser(choice.id)),
        ),
      if (_server.password && _server.ldap)
        SheetAction(
          LucideIcons.building2,
          _ldap ? 'Use your email or username' : 'Use your AD/LDAP account',
          onTap: () => close(
            () => setState(() {
              _picked = !_picked;
              problem = null;
            }),
          ),
        ),
      SheetAction(
        LucideIcons.keyRound,
        'Use a personal access token',
        onTap: () => close(() => _push(this.context, TokenScreen(_server))),
      ),
      if (_server.signUp case final page?)
        SheetAction(
          LucideIcons.userPlus,
          'Create an account',
          onTap: () => close(() => launchUrl(.parse(page))),
        ),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final forgot = _ldap ? null : _server.forgotPassword;
    return _Form(
      title: 'Sign in',
      about: _server.host,
      children: _server.password || _server.ldap
          ? [
              Column(
                crossAxisAlignment: .stretch,
                spacing: forgot == null ? 16 : 0,
                children: [
                  LabeledField(
                    label: _ldap ? 'AD/LDAP username' : 'Email or username',
                    controller: _login,
                    autofocus: true,
                    keyboard: .emailAddress,
                    autofill: const [AutofillHints.username],
                    action: .next,
                  ),
                  LabeledField(
                    label: 'Password',
                    controller: _password,
                    problem: _wrong ? problem : null,
                    hidden: !_shown,
                    autofill: const [AutofillHints.password],
                    action: .go,
                    onSubmitted: _withPassword,
                    beside: forgot == null
                        ? null
                        : TextButton(
                            onPressed: () => launchUrl(.parse(forgot)),
                            style: TextButton.styleFrom(
                              minimumSize: const .new(44, 0),
                              padding: const .only(top: 16),
                              textStyle: TextTheme.of(context).labelLarge!
                                  .copyWith(fontWeight: .w500),
                            ),
                            child: const Text('Forgot password?'),
                          ),
                    end: IconButton(
                      tooltip: _shown ? 'Hide password' : 'Show password',
                      onPressed: () => setState(() => _shown = !_shown),
                      icon: Icon(_shown ? LucideIcons.eyeOff : LucideIcons.eye, size: 20),
                    ),
                  ),
                ],
              ),
              if (problem case final problem? when !_wrong) Problem(problem),
              _Buttons([
                MainButton('Sign in', busy: busy, onPressed: _withPassword),
                TextButton(
                  onPressed: busy ? null : _otherWays,
                  child: const Text('Other ways to sign in', textAlign: .center),
                ),
              ]),
            ]
          : [
              if (problem case final problem?) Problem(problem),
              _Buttons([
                Column(
                  crossAxisAlignment: .stretch,
                  spacing: 12,
                  children: [
                    for (final (at, choice) in _server.browser.indexed)
                      if (at == 0)
                        MainButton(
                          'Continue with ${choice.name}',
                          busy: busy,
                          onPressed: () => _inBrowser(choice.id),
                        )
                      else
                        OutlinedButton(
                          onPressed: busy ? null : () => _inBrowser(choice.id),
                          child: Text('Continue with ${choice.name}', textAlign: .center),
                        ),
                  ],
                ),
                TextButton(
                  onPressed: busy ? null : () => _push(context, TokenScreen(_server)),
                  child: const Text('Use a personal access token', textAlign: .center),
                ),
                if (_server.signUp case final page?)
                  TextButton(
                    onPressed: () => launchUrl(.parse(page)),
                    child: const Text('Create an account', textAlign: .center),
                  ),
              ]),
            ],
    );
  }
}

/// Asks for the code from an authenticator app.
class const CodeScreen(
  final rust.ServerInfo server, {
  super.key,
  required final Future<rust.SignInAnswer> Function(String code) onCode,
}) extends StatefulWidget {
  @override
  State<CodeScreen> createState() => _CodeScreenState();
}

class _CodeScreenState extends State<CodeScreen> with _Asks {
  final _code = TextEditingController();

  @override
  void dispose() {
    _code.dispose();
    super.dispose();
  }

  Future<void> _verify() => ask(() async {
    final answer = await widget.onCode(_code.text);
    if (!mounted) return;
    switch (answer) {
      case rust.SignInAnswer_Done(:final account):
        await _enter(context, account);
      case rust.SignInAnswer_NeedsCode():
        _code.clear();
        problem = 'That code is not right. Enter the one your app shows now.';
      case rust.SignInAnswer_WrongPassword(:final message) ||
          rust.SignInAnswer_Failed(:final message):
        // The sixth digit is what tries again.
        _code.clear();
        problem = message;
    }
  });

  @override
  Widget build(BuildContext context) => _Form(
    title: 'Enter your code',
    about: 'From your authenticator app',
    children: [
      _CodeField(_code, onDone: _verify),
      // Room for two lines whatever it says, so the boxes above stay put.
      ConstrainedBox(
        constraints: BoxConstraints(
          minHeight: MediaQuery.textScalerOf(context).scale(13) * 1.375 * 2,
        ),
        child: Align(
          alignment: .topCenter,
          child: switch (problem) {
            _ when busy => const SizedBox.square(
              dimension: 20,
              child: CircularProgressIndicator.adaptive(semanticsLabel: 'Signing in'),
            ),
            final problem? => Problem(problem),
            null => const Note('Signs you in after the sixth digit.'),
          },
        ),
      ),
    ],
  );
}

/// Signs in with a token made in Mattermost's own settings.
class const TokenScreen(final rust.ServerInfo server, {super.key}) extends StatefulWidget {
  @override
  State<TokenScreen> createState() => _TokenScreenState();
}

class _TokenScreenState extends State<TokenScreen> with _Asks {
  final _token = TextEditingController();

  @override
  void dispose() {
    _token.dispose();
    super.dispose();
  }

  Future<void> _signIn() => ask(() async {
    if (_token.text.trim().isEmpty) {
      problem = 'Paste a personal access token.';
      return;
    }
    final answer = await rust.signInWithToken(server: widget.server, token: _token.text);
    if (!mounted) return;
    switch (answer) {
      case rust.SignInAnswer_Done(:final account):
        await _enter(context, account);
      case rust.SignInAnswer_WrongPassword(:final message) ||
          rust.SignInAnswer_Failed(:final message):
        problem = message;
      case rust.SignInAnswer_NeedsCode():
        problem = 'The server asked for a code, which a token does not have.';
    }
  });

  @override
  Widget build(BuildContext context) => _Form(
    title: 'Use an access token',
    about: widget.server.host,
    children: [
      LabeledField(
        label: 'Personal access token',
        controller: _token,
        problem: problem,
        note: 'In Mattermost, it is under Profile, Security, Personal Access Tokens.',
        hidden: true,
        autofocus: true,
        action: .go,
        onSubmitted: _signIn,
      ),
      MainButton('Sign in', busy: busy, onPressed: _signIn),
    ],
  );
}

/// Opens the account behind the sign-in screens, then closes them, so it is
/// complete when it shows. Done once they are out of sight.
Future<void> _enter(BuildContext context, String account) async {
  TextInput.finishAutofillContext();
  final core = Core.read(context);
  final navigator = Navigator.of(context);
  final screen = ModalRoute.of(context);
  core.entering = true;
  try {
    await core.openAccount(account);
    navigator.popUntil((route) => route.isFirst);
    if (screen != null && !screen.isFirst) await screen.completed;
  } finally {
    core.entering = false;
    core.look();
  }
}

/// Signs out, once the user is sure.
Future<void> signOut(BuildContext context, {VoidCallback? onSure}) async {
  final core = Core.read(context);
  final sure = await confirm(
    context,
    title: 'Sign out?',
    text: 'Drafts and messages that were not sent are deleted from this phone.',
    action: 'Sign out',
  );
  if (!sure || !context.mounted) return;
  onSure?.call();
  await core.signOut();
}

/// The row that signs out.
class const SignOutRow({super.key}) extends StatefulWidget {
  @override
  State<SignOutRow> createState() => _SignOutRowState();
}

class _SignOutRowState extends State<SignOutRow> {
  bool _busy = false;

  Future<void> _signOut() async {
    await signOut(context, onSure: () => setState(() => _busy = true));
    if (mounted) setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final color = ColorScheme.of(context).error;
    return ListTile(
      enabled: !_busy,
      onTap: _signOut,
      leading: Icon(LucideIcons.logOut, size: 20, color: color),
      title: Text(_busy ? 'Signing out…' : 'Sign out'),
      textColor: color,
    );
  }
}

/// Something asked of the server: whether it is still answering, and what was
/// wrong with the answer.
mixin _Asks<T extends StatefulWidget> on State<T> {
  bool busy = false;
  String? problem;

  Future<void> ask(Future<void> Function() request) async {
    if (busy) return;
    setState(() {
      busy = true;
      problem = null;
    });
    try {
      await request();
    } finally {
      if (mounted) setState(() => busy = false);
    }
  }
}

/// A box for each of the six digits. One field over all of them takes what is
/// typed, pasted or filled in by the phone.
class const _CodeField(final TextEditingController code, {required final VoidCallback onDone})
    extends StatefulWidget {
  @override
  State<_CodeField> createState() => _CodeFieldState();
}

class _CodeFieldState extends State<_CodeField> {
  static const _digits = 6;
  final _focus = FocusNode();

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final digit = TextTheme.of(context).titleLarge!;
    Widget box(int at) => Expanded(
      child: Container(
        height: 52,
        alignment: .center,
        decoration: BoxDecoration(
          color: colors.surfaceContainer,
          borderRadius: const .all(.circular(10)),
        ),
        child: at < widget.code.text.length
            ? Text(widget.code.text[at], style: digit)
            : at == widget.code.text.length && _focus.hasFocus
            ? Container(width: 2, height: 24, color: colors.primary)
            : null,
      ),
    );
    return ListenableBuilder(
      listenable: .merge([widget.code, _focus]),
      builder: (context, _) => Stack(
        children: [
          // The boxes share the width, so the digits can only grow so far.
          MediaQuery.withClampedTextScaling(
            maxScaleFactor: 1.6,
            child: ExcludeSemantics(
              child: Row(spacing: 8, children: [for (var at = 0; at < _digits; at++) box(at)]),
            ),
          ),
          Positioned.fill(
            child: Semantics(
              container: true,
              label: 'Authentication code',
              child: TextField(
                controller: widget.code,
                focusNode: _focus,
                autofocus: true,
                expands: true,
                maxLines: null,
                showCursor: false,
                // There is nothing to select in it, only something to paste.
                enableInteractiveSelection: widget.code.text.isEmpty,
                style: const TextStyle(color: Colors.transparent),
                keyboardType: .number,
                autofillHints: const [AutofillHints.oneTimeCode],
                inputFormatters: [
                  FilteringTextInputFormatter.digitsOnly,
                  LengthLimitingTextInputFormatter(_digits),
                ],
                onChanged: (code) {
                  if (code.length == _digits) widget.onDone();
                },
                decoration: const InputDecoration.collapsed(hintText: null),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// A screen's main button with the quieter ones below it.
class const _Buttons(final List<Widget> buttons) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Column(crossAxisAlignment: .stretch, spacing: 4, children: buttons);
}

/// One step of signing in: the mark, what is asked and a few fields, in the
/// middle of the room there is. When [arriving], the mark comes there from the
/// splash, and the rest appears around it.
class const _Form({
  required final String title,
  required final String about,
  required final List<Widget> children,
  final bool arriving = false,
}) extends StatefulWidget {
  @override
  State<_Form> createState() => _FormState();
}

class _FormState extends State<_Form> with SingleTickerProviderStateMixin {
  static const _bar = 44.0;
  late final _arrival = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 850),
    value: widget.arriving ? 0 : 1,
  );
  // The iPhone first fades its launch screen into the app's.
  late final _move = CurvedAnimation(
    parent: _arrival,
    curve: const Interval(.35, .85, curve: Curves.easeInOutCubic),
  );
  late final _appear = CurvedAnimation(parent: _arrival, curve: const Interval(.8, 1));

  @override
  void initState() {
    super.initState();
    if (!widget.arriving) return;
    // The first frame takes longest, and would take the start of the way.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      MediaQuery.reduceMotionOf(context) ? _arrival.value = 1 : _arrival.forward();
    });
  }

  @override
  void dispose() {
    _move.dispose();
    _appear.dispose();
    _arrival.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    // On its side, a phone has room for a box above the keyboard and no more.
    final low = MediaQuery.heightOf(context) < 500;
    final media = MediaQuery.of(context);
    final top = media.viewPadding.top + _bar;
    return Screen(
      appBar: AppBar(toolbarHeight: _bar, title: low ? Text(widget.title) : null),
      body: AutofillGroup(
        // The phone offers to keep a password once it was right.
        onDisposeAction: .cancel,
        child: LayoutBuilder(
          builder: (context, room) {
            // In the middle of the screen, or of what the keyboard leaves of it.
            final keyboard = media.size.height - top - room.maxHeight;
            final below = max(16 + MediaQuery.paddingOf(context).bottom, top - keyboard);
            return SingleChildScrollView(
              // The mark starts further down than the keyboard may leave room.
              clipBehavior: .none,
              keyboardDismissBehavior: .onDrag,
              physics: const AlwaysScrollableScrollPhysics(),
              child: Container(
                constraints: BoxConstraints(minHeight: room.maxHeight),
                padding: .fromLTRB(24, 0, 24, below),
                alignment: .center,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 480 - 2 * 24),
                  child: Column(
                    mainAxisSize: .min,
                    crossAxisAlignment: .stretch,
                    children: [
                      if (!low) ...[ArrivingMark(arriving: _move), const SizedBox(height: 12)],
                      FadeTransition(
                        // What is typed in stays so when the phone is turned.
                        key: const ValueKey('fields'),
                        opacity: _appear,
                        child: Column(
                          crossAxisAlignment: .stretch,
                          spacing: 16,
                          children: [
                            if (!low)
                              Column(
                                key: const ValueKey('title'),
                                spacing: 4,
                                children: [
                                  Semantics(
                                    header: true,
                                    child: Text(
                                      widget.title,
                                      textAlign: .center,
                                      style: text.titleLarge,
                                    ),
                                  ),
                                  Text(
                                    widget.about,
                                    textAlign: .center,
                                    style: text.bodyMedium!.copyWith(
                                      color: ColorScheme.of(context).onSurfaceVariant,
                                    ),
                                  ),
                                ],
                              ),
                            ...widget.children,
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}
