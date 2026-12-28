import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'core.dart';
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
    final sure = await confirm(
      context,
      title: 'Sign out of ${account.info.host}?',
      text: 'Drafts and messages that were not sent are deleted from this phone.',
      action: 'Sign out',
    );
    if (sure) await core.leave(account);
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final accounts = core.accounts;
    final colors = ColorScheme.of(context);
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Servers')),
      body: ListView(
        children: [
          for (final account in accounts.all)
            ListTile(
              minTileHeight: 60,
              minLeadingWidth: 20,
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
              trailing: account == accounts.current
                  ? Padding(
                      padding: const .only(right: 12),
                      child: Icon(LucideIcons.check, size: 20, color: colors.primary),
                    )
                  : Row(
                      mainAxisSize: .min,
                      children: [
                        if (core.mentionsOn(account) > 0) MentionBadge(core.mentionsOn(account)),
                        IconButton(
                          tooltip: 'Sign out of ${account.info.host}',
                          onPressed: () => _leave(context, account),
                          icon: Icon(LucideIcons.logOut, size: 20, color: colors.onSurfaceVariant),
                        ),
                      ],
                    ),
            ),
          const Divider(),
          ListTile(
            minTileHeight: 52,
            minLeadingWidth: 20,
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
