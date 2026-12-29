import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// Opens the user's access tokens once they are known, or take too long.
Future<void> openTokens(BuildContext context) {
  final core = Core.read(context);
  return openList(
    context,
    load: rust.loadTokens,
    ready: () => core.tokens != null,
    builder: (_) => const TokensScreen(),
  );
}

/// The user's personal access tokens. [openTokens] opens it.
class const TokensScreen({super.key}) extends StatefulWidget {
  @override
  State<TokensScreen> createState() => _TokensScreenState();
}

class _TokensScreenState extends State<TokensScreen> with Waits {
  Future<void> _delete(AccessToken token) async {
    final sure = await confirm(
      context,
      title: 'Delete this token?',
      text: 'Whatever uses it can no longer act as you.',
      action: 'Delete',
    );
    if (sure) rust.deleteToken(id: token.id);
  }

  void _show(AccessToken token) => showActions(
    context,
    _name(token),
    about: 'Token ID: ${token.id}',
    [
      (
        token.active ? LucideIcons.circleOff : LucideIcons.circleCheck,
        token.active ? 'Turn off' : 'Turn on',
        () => rust.setTokenActive(id: token.id, active: !token.active),
      ),
    ],
    last: ('Delete', () => _delete(token)),
  );

  @override
  Widget build(BuildContext context) {
    final tokens = Core.of(context).tokens;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Access tokens'),
        bottom: const BarLine(),
        actions: [
          BarButton(
            'Create',
            onPressed: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const NewTokenScreen()),
            ),
          ),
        ],
      ),
      body: tokens == null
          ? waiting()
          : ListView(
              padding: rowsPadding(context),
              children: [
                const Padding(
                  padding: .all(16),
                  child: Note(
                    'Tokens let scripts and integrations act as you. Keep them as safe as your '
                    'password.',
                  ),
                ),
                if (tokens.isEmpty) const EmptyNote('No tokens yet.'),
                for (final token in tokens)
                  SettingRow(
                    LucideIcons.squareTerminal,
                    _name(token),
                    value: token.active ? null : 'Off',
                    onTap: () => _show(token),
                  ),
              ],
            ),
    );
  }
}

String _name(AccessToken token) => token.description.isEmpty ? 'Untitled token' : token.description;

/// Makes a token, and shows it the one time the server does.
class const NewTokenScreen({super.key}) extends StatefulWidget {
  @override
  State<NewTokenScreen> createState() => _NewTokenScreenState();
}

class _NewTokenScreenState extends State<NewTokenScreen> {
  final _purpose = TextEditingController();
  late final StreamSubscription<String> _created;
  late final StreamSubscription<String> _failures;
  String? _token;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _created = core.tokenCreated.stream.listen((token) => setState(() => _token = token));
    _failures = core.failures.stream.listen((_) => setState(() => _busy = false));
  }

  @override
  void dispose() {
    _created.cancel();
    _failures.cancel();
    _purpose.dispose();
    super.dispose();
  }

  void _create() {
    final purpose = _purpose.text.trim();
    if (purpose.isEmpty || _busy) return;
    rust.createToken(description: purpose);
    setState(() => _busy = true);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(titleSpacing: 0, title: const Text('Create token'), bottom: const BarLine()),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: pagePadding(context),
      children: [
        Column(
          crossAxisAlignment: .stretch,
          spacing: 16,
          children: switch (_token) {
            null => [
              LabeledField(
                label: 'What it’s for',
                controller: _purpose,
                autofocus: true,
                action: .done,
                onSubmitted: _create,
              ),
              MainButton('Create', busy: _busy, onPressed: _create),
            ],
            final token => [
              ShownOnce(
                'Copy this token now. You won’t be able to see it again.',
                values: {'Token': token},
              ),
            ],
          },
        ),
      ],
    ),
  );
}
