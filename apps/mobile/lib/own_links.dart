import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'links.dart';
import 'parts.dart';
import 'src/rust/api/choices.dart' as rust;
import 'src/rust/api/choices.dart' show OwnLink;

/// Opens the user's own links on a channel.
void openOwnLinks(BuildContext context, String channelId) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => OwnLinksScreen(channelId)));

/// Keeps a link of a message on its channel, for the account it was read with.
/// Asks which when it has more.
Future<void> keepOneOf(BuildContext context, String account, List<OwnLink> links) async {
  final core = Core.read(context);
  final messenger = ScaffoldMessenger.of(context);
  final link = links.length == 1
      ? links.single
      : await pickOne(
          context,
          title: 'Add to my links',
          choices: [for (final link in links) (link, link.name)],
        );
  if (link == null || !core.goesTo(account, 'Add it again.')) return;
  final OwnLink(:channelId, :name, :url) = link;
  rust.keepLink(account: account, channelId: channelId, name: name, url: url);
  messenger
    ..hideCurrentSnackBar()
    ..showSnackBar(const SnackBar(content: Text('Added to my links in this channel')));
}

/// The links the user keeps on a channel, which nobody else sees.
class const OwnLinksScreen(final String channelId, {super.key}) extends StatelessWidget {
  void _remove(BuildContext context, List<OwnLink> links, OwnLink link) {
    final core = Core.read(context);
    final account = core.account;
    rust.forgetLink(channelId: channelId, url: link.url);
    ScaffoldMessenger.of(context)
      ..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          content: Text('Removed “${link.name}”'),
          persist: false,
          action: SnackBarAction(
            label: 'Undo',
            onPressed: () =>
                rust.restoreLinks(account: account, channelId: channelId, links: links),
          ),
        ),
      );
  }

  @override
  Widget build(BuildContext context) {
    // It says when they change.
    Core.of(context);
    final links = rust.channelLinks(channelId: channelId);
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('My links'),
        bottom: const BarLine(),
        actions: [
          BarButton(
            'Add',
            onPressed: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => OwnLinkScreen(channelId)),
            ),
          ),
        ],
      ),
      body: links.isEmpty
          ? const EmptyNote('Keep links you need in this channel here. Only you see them.')
          : ListView.builder(
              padding: rowsPadding(context),
              itemCount: links.length,
              itemBuilder: (context, index) {
                final link = links[index];
                return ListTile(
                  minTileHeight: 60,
                  contentPadding: const .only(left: 16, right: 4),
                  leading: Icon(LucideIcons.link, size: 20, color: quiet),
                  title: Text(
                    link.name,
                    maxLines: 2,
                    overflow: .ellipsis,
                    style: TextTheme.of(context).bodyLarge,
                  ),
                  subtitle: link.host == link.name
                      ? null
                      : Text(link.host, maxLines: 1, overflow: .ellipsis),
                  trailing: IconButton(
                    tooltip: 'More for ${link.name}',
                    onPressed: () => showActions(
                      context,
                      link.name,
                      [
                        (
                          LucideIcons.copy,
                          'Copy link',
                          () {
                            Clipboard.setData(ClipboardData(text: link.url));
                            ScaffoldMessenger.of(context)
                                .showSnackBar(const SnackBar(content: Text('Link copied')));
                          },
                        ),
                      ],
                      last: ('Remove', () => _remove(context, links, link)),
                    ),
                    icon: Icon(LucideIcons.ellipsis, size: 20, color: quiet),
                  ),
                  onTap: () => followLink(context, link.url, disguise: link.disguise),
                );
              },
            ),
    );
  }
}

/// Adds a link to the user's own on a channel.
class const OwnLinkScreen(final String channelId, {super.key}) extends StatefulWidget {
  @override
  State<OwnLinkScreen> createState() => _OwnLinkScreenState();
}

class _OwnLinkScreenState extends State<OwnLinkScreen> with ForAccount {
  final _link = TextEditingController();
  final _name = TextEditingController();
  bool _wrong = false;

  @override
  void dispose() {
    _link.dispose();
    _name.dispose();
    super.dispose();
  }

  void _add() {
    if (!mayGo('Add it again.')) return;
    final added = rust.keepLink(
      account: account,
      channelId: widget.channelId,
      name: _name.text,
      url: _link.text,
    );
    if (!added) return setState(() => _wrong = true);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Add a link'),
      bottom: const BarLine(),
      actions: [BarButton('Add', onPressed: _add)],
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: pagePadding(context),
      children: [
        LabeledField(
          label: 'Link',
          controller: _link,
          hint: 'https://example.com',
          problem: _wrong ? 'Enter a web address, such as example.com.' : null,
          keyboard: .url,
          action: .next,
          autofocus: true,
          onChanged: (_) => setState(() => _wrong = false),
        ),
        const SizedBox(height: 16),
        LabeledField(
          label: 'Name (optional)',
          controller: _name,
          sentences: true,
          action: .done,
          note: 'Only you see it, on all your devices. A channel keeps your 10 newest links.',
          onSubmitted: _add,
        ),
      ],
    ),
  );
}
