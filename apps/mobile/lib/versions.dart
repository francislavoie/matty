import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'dates.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Opens what a message said before, once it is there or it takes too long.
Future<void> openVersions(BuildContext context, PostRow post) async {
  final core = Core.read(context);
  core.versions.remove(post.id);
  unawaited(rust.loadVersions(postId: post.id));
  await core.until(() => core.versions.containsKey(post.id), const Duration(milliseconds: 400));
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => VersionsScreen(post)));
}

/// What one of the user's messages says and said, to bring an earlier version
/// back. [openVersions] opens it.
class const VersionsScreen(final PostRow post, {super.key}) extends StatefulWidget {
  @override
  State<VersionsScreen> createState() => _VersionsScreenState();
}

class _VersionsScreenState extends State<VersionsScreen> with Waits, ForAccount {
  void _restore(Version earlier, Version current) {
    final id = widget.post.id;
    final core = Core.read(context);
    if (!mayGo('Restore it again.')) return;
    rust.editMessage(account: account, postId: id, message: earlier.source, removed: const []);
    ScaffoldMessenger.of(context)
      ..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          content: const Text('Message restored'),
          duration: const Duration(seconds: 6),
          persist: false,
          action: SnackBarAction(
            label: 'Undo',
            onPressed: () {
              // Another account can open while this shows.
              if (core.account != account) return;
              rust.editMessage(
                account: account,
                postId: id,
                message: current.source,
                removed: const [],
              );
            },
          ),
        ),
      );
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(titleSpacing: 0, title: const Text('Edit history'), bottom: const BarLine()),
    body: switch (Core.of(context).versions[widget.post.id]) {
      null => waiting(),
      final rows => ListView.separated(
        padding: rowsPadding(context),
        itemCount: rows.length,
        separatorBuilder: (_, _) => const Divider(),
        itemBuilder: (context, index) => _version(rows[index], index == 0 ? null : rows.first),
      ),
    },
  );

  /// [current] is null for the message as it is.
  Widget _version(Version version, Version? current) {
    final text = TextTheme.of(context);
    final at = Moment(version.at);
    return Padding(
      padding: const .symmetric(horizontal: 16, vertical: 12),
      child: Column(
        crossAxisAlignment: .start,
        spacing: 4,
        children: [
          Row(
            spacing: 8,
            children: [
              Expanded(
                child: Text(
                  '${current == null ? 'Current version' : 'Earlier version'}\n'
                  '${at.day(context)} at ${at.time(context)}',
                  style: text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
                ),
              ),
              if (current != null && widget.post.canEdit)
                TextButton(
                  onPressed: () => _restore(version, current),
                  child: const Text('Restore'),
                ),
            ],
          ),
          DefaultTextStyle.merge(style: text.bodyLarge, child: Blocks(version.blocks)),
        ],
      ),
    );
  }
}
