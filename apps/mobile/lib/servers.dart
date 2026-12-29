import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'sign_in.dart';

/// Shows an account in place of the open one, or asks to sign in to it again
/// when its session ended.
Future<void> openServer(BuildContext context, SavedAccount account) async {
  final navigator = Navigator.of(context);
  if (account.expired) {
    await navigator.push(
      MaterialPageRoute<void>(builder: (_) => ServerScreen(again: account, adding: true)),
    );
    return;
  }
  final core = Core.read(context);
  if (account != core.accounts.current) await core.show(account);
  navigator.popUntil((route) => route.isFirst);
}

/// The servers the user is signed in to.
class const ServersScreen({super.key}) extends StatelessWidget {
  Future<void> _leave(BuildContext context, SavedAccount account) async {
    final core = Core.read(context);
    if (account == core.accounts.current) return signOut(context);
    final sure = await confirm(
      context,
      title: 'Sign out of ${account.info.host}?',
      text: 'Drafts and messages that were not sent are deleted from this phone.',
      action: 'Sign out',
    );
    if (sure) await core.leave(account);
  }

  Future<void> _showMenu(BuildContext context, SavedAccount account) {
    final screen = lasting(context);
    return showActions(
      screen,
      account.name,
      [
        (
          LucideIcons.pencil,
          'Rename',
          () =>
              Navigator.push(screen, MaterialPageRoute<void>(builder: (_) => _NameScreen(account))),
        ),
      ],
      last: ('Sign out', () => _leave(screen, account)),
      lastIcon: LucideIcons.logOut,
    );
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final accounts = core.accounts;
    final colors = ColorScheme.of(context);
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Servers'), bottom: const BarLine()),
      body: ListView(
        padding: rowsPadding(context),
        children: [
          for (final account in accounts.all)
            ListTile(
              minTileHeight: 60,
              contentPadding: const .only(left: 16, right: 4),
              leading: const Icon(LucideIcons.server, size: 20),
              title: Semantics(
                value: core.isUnread(account) ? 'Unread' : null,
                child: Text(
                  account.name,
                  style: TextStyle(fontWeight: core.isUnread(account) ? .w600 : .w400),
                ),
              ),
              subtitle: Text(
                account.expired
                    ? 'Sign in again'
                    : account.name == account.info.host
                    ? account.info.name
                    : '${account.info.name} · ${account.info.host}',
              ),
              selected: account == accounts.current,
              onTap: () => openServer(context, account),
              onLongPress: () => _showMenu(context, account),
              trailing: Row(
                mainAxisSize: .min,
                children: [
                  if (account == accounts.current)
                    Icon(LucideIcons.check, size: 20, color: colors.primary)
                  else if (core.mentionsOn(account) > 0)
                    MentionBadge(core.mentionsOn(account)),
                  IconButton(
                    tooltip: 'More for ${account.name}',
                    onPressed: () => _showMenu(context, account),
                    icon: Icon(LucideIcons.ellipsis, size: 20, color: colors.onSurfaceVariant),
                  ),
                ],
              ),
            ),
          const Divider(),
          ListTile(
            minTileHeight: 52,
            leading: const Icon(LucideIcons.plus, size: 20),
            title: const Text('Add a server'),
            onTap: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const ServerScreen(adding: true)),
            ),
          ),
        ],
      ),
    );
  }
}

/// What the user calls a server on this phone. Saved empty, its own name is
/// back.
class const _NameScreen(final SavedAccount account) extends StatefulWidget {
  @override
  State<_NameScreen> createState() => _NameScreenState();
}

class _NameScreenState extends State<_NameScreen> {
  late final _name = TextEditingController(text: widget.account.label);

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _save() {
    Core.read(context).nameServer(widget.account, _name.text.trim());
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Rename server'),
      bottom: const BarLine(),
      actions: [BarButton('Save', onPressed: _save)],
    ),
    body: ListView(
      padding: const .all(16),
      children: [
        LabeledField(
          label: 'Your name for it',
          controller: _name,
          hint: widget.account.realName,
          autofocus: true,
          words: true,
          action: .done,
          note: 'Only on this phone. Leave it empty to use its own name.',
          onSubmitted: _save,
        ),
      ],
    ),
  );
}
