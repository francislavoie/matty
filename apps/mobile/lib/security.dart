import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'apps.dart';
import 'core.dart';
import 'dates.dart';
import 'form.dart';
import 'mfa.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;
import 'tokens.dart';

/// The user's password and the devices they are signed in on.
class const SecurityScreen({super.key}) extends StatefulWidget {
  @override
  State<SecurityScreen> createState() => _SecurityScreenState();
}

class _SecurityScreenState extends State<SecurityScreen> with Waits, ForAccount {
  @override
  void initState() {
    super.initState();
    rust.loadDevices();
  }

  Future<void> _signOut(Device device) async {
    final sure = await confirm(
      context,
      title: 'Sign out this device?',
      text:
          '${device.name} has to sign in again. If it is this phone, you are signed out here too.',
      action: 'Sign out',
    );
    if (sure) rust.signOutDevice(id: device.id);
  }

  Future<void> _turnOffMfa() async {
    final sure = await confirm(
      context,
      title: 'Turn off multi-factor authentication?',
      text: 'Signing in then asks for your password only.',
      action: 'Turn off',
    );
    if (sure) rust.setMfa(on_: false, code: '');
  }

  Future<void> _deactivate() async {
    final sure = await confirm(
      context,
      title: 'Deactivate your account?',
      text:
          'You are signed out on every device, and this phone deletes what it has of the account. '
          'Only a system admin can turn it back on.',
      action: 'Deactivate',
    );
    if (sure && mounted && mayGo('Deactivate it again.')) Core.read(context).deactivate(account);
  }

  @override
  Widget build(BuildContext context) {
    void open(Widget screen) =>
        Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));
    final core = Core.of(context);
    final service = core.me?.signIn ?? '';
    final devices = core.devices;
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Security'), bottom: const BarLine()),
      body: ListView(
        padding: const .only(bottom: 16),
        children: [
          if (service.isEmpty)
            SettingRow(
              LucideIcons.keyRound,
              'Change password',
              onTap: () => open(const PasswordScreen()),
            )
          else
            Padding(
              padding: const .all(16),
              child: Note(
                'You sign in through $service, which keeps your password. Change it there.',
              ),
            ),
          switch (core.me?.mfa) {
            null || .unavailable => const SizedBox.shrink(),
            .off => SettingRow(
              LucideIcons.smartphone,
              'Multi-factor authentication',
              value: 'Off',
              onTap: () => open(const MfaScreen()),
            ),
            .on_ => SettingRow(
              LucideIcons.smartphone,
              'Multi-factor authentication',
              value: 'On',
              onTap: _turnOffMfa,
            ),
            .required_ => const SettingRow(
              LucideIcons.smartphone,
              'Multi-factor authentication',
              value: 'On, as your server requires',
            ),
          },
          if (core.me?.hasTokens ?? false)
            SettingRow(
              LucideIcons.squareTerminal,
              'Personal access tokens',
              onTap: () => open(const TokensScreen()),
            ),
          if (core.me?.hasApps ?? false)
            SettingRow(
              LucideIcons.blocks,
              'Authorized apps',
              onTap: () => open(const AppsScreen()),
            ),
          const Divider(),
          Padding(
            padding: const .fromLTRB(16, 16, 16, 8),
            child: Column(
              crossAxisAlignment: .stretch,
              spacing: 4,
              children: [
                Semantics(
                  header: true,
                  child: Text(
                    'Signed-in devices',
                    style: TextTheme.of(context).labelLarge!
                        .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
                  ),
                ),
                const Note('Sign out a device you don’t recognize or no longer use.'),
              ],
            ),
          ),
          if (devices == null)
            Padding(padding: const .all(16), child: waiting())
          else
            for (final device in devices)
              ListTile(
                minTileHeight: 60,
                contentPadding: const .only(left: 16, right: 4),
                title: Text(device.name),
                subtitle: Text('Last active: ${Moment(device.activeAt).short(context)}'),
                trailing: MergeSemantics(
                  child: Semantics(
                    label: device.name,
                    child: BarButton('Sign out', onPressed: () => _signOut(device)),
                  ),
                ),
              ),
          if (core.me?.canDeactivate ?? false) ...[
            const Divider(),
            ListTile(
              leading: const Icon(LucideIcons.userX, size: 20),
              title: const Text('Deactivate account'),
              textColor: ColorScheme.of(context).error,
              iconColor: ColorScheme.of(context).error,
              onTap: _deactivate,
            ),
          ],
        ],
      ),
    );
  }
}

/// Changes the user's password.
class const PasswordScreen({super.key}) extends StatefulWidget {
  @override
  State<PasswordScreen> createState() => _PasswordScreenState();
}

class _PasswordScreenState extends State<PasswordScreen> with ForAccount {
  final _current = TextEditingController();
  final _chosen = TextEditingController();
  final _again = TextEditingController();
  final _rules = rust.passwordRules();
  late final StreamSubscription<void> _changed;
  late final StreamSubscription<String> _failures;
  bool _changing = false;

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _changed = core.passwordChanged.stream.listen((_) {
      if (!mounted) return;
      ScaffoldMessenger.of(context)
          .showSnackBar(const SnackBar(content: Text('Password changed.')));
      Navigator.pop(context);
    });
    _failures = core.failures.stream.listen((_) => setState(() => _changing = false));
  }

  @override
  void dispose() {
    _changed.cancel();
    _failures.cancel();
    for (final field in [_current, _chosen, _again]) {
      field.dispose();
    }
    super.dispose();
  }

  PasswordProblem? get _problem =>
      rust.passwordProblem(current: _current.text, chosen: _chosen.text, again: _again.text);

  bool get _ready =>
      !_changing && _current.text.isNotEmpty && _chosen.text.isNotEmpty && _problem == null;

  void _change() {
    if (!_ready) return;
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    if (!mayGo('Change it again.')) return;
    rust.changePassword(account: account, current: _current.text, chosen: _chosen.text);
    setState(() => _changing = true);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: Listenable.merge([_current, _chosen, _again]),
    builder: (context, _) {
      final problem = _problem;
      return Screen(
        appBar: AppBar(
          titleSpacing: 0,
          title: const Text('Change password'),
          bottom: const BarLine(),
          actions: [BarButton('Save', onPressed: _ready ? _change : null)],
        ),
        body: ListView(
          keyboardDismissBehavior: .onDrag,
          padding: const .all(16),
          children: [
            AutofillGroup(
              child: Column(
                spacing: 16,
                children: [
                  LabeledField(
                    label: 'Current password',
                    controller: _current,
                    hidden: true,
                    autofill: const [AutofillHints.password],
                    action: .next,
                  ),
                  LabeledField(
                    label: 'New password',
                    controller: _chosen,
                    hidden: true,
                    autofill: const [AutofillHints.newPassword],
                    action: .next,
                    note: _rulesText(_rules),
                    problem: problem == .same
                        ? 'The new password is the same as the current one.'
                        : null,
                  ),
                  LabeledField(
                    label: 'Confirm new password',
                    controller: _again,
                    hidden: true,
                    autofill: const [AutofillHints.newPassword],
                    action: .done,
                    onSubmitted: _change,
                    // Not while the first letters are being typed.
                    problem: _again.text.isEmpty
                        ? null
                        : switch (problem) {
                            .weak => 'The new password doesn’t meet these rules yet.',
                            .mismatch => 'The new passwords don’t match.',
                            _ => null,
                          },
                  ),
                ],
              ),
            ),
          ],
        ),
      );
    },
  );
}

/// The server's rules in a sentence.
String _rulesText(PasswordRules rules) {
  final parts = [
    if (rules.lowercase) 'a lowercase letter',
    if (rules.uppercase) 'an uppercase letter',
    if (rules.number) 'a number',
    if (rules.symbol) 'a symbol such as ! or #',
  ];
  final length = 'At least ${rules.minLength} characters';
  return switch (parts) {
    [] => '$length.',
    [final only] => '$length, with $only.',
    [...final rest, final last] => '$length, with ${rest.join(', ')} and $last.',
  };
}
