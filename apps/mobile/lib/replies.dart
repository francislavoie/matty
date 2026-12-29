import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/choices.dart' as rust;
import 'src/rust/api/choices.dart' show Reply;

/// Asks for one of the user's saved replies to put in a message, which has
/// [written] in it so far.
Future<String?> pickReply(
  BuildContext context,
  String channelId,
  String rootId, {
  required String written,
}) => Navigator.push(
  context,
  MaterialPageRoute<String>(builder: (_) => RepliesScreen(channelId, rootId, written: written)),
);

/// The user's saved replies. [pickReply] opens it.
class const RepliesScreen(
  final String channelId,
  final String rootId, {
  super.key,
  required final String written,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    // It says when they change.
    final core = Core.of(context);
    final replies = rust.savedReplies(
      channelId: channelId,
      rootId: rootId,
      date: MaterialLocalizations.of(context).formatShortDate(DateTime.now()),
    );
    void open([Reply? reply]) => Navigator.push(
      context,
      MaterialPageRoute<void>(builder: (_) => ReplyScreen(reply, written: written)),
    );
    final pins = core.replyPins(channelId);
    final pinned = [for (final slot in pins) ...replies.where((reply) => reply.slot == slot)];
    final rest = [
      for (final reply in replies)
        if (!pins.contains(reply.slot)) reply,
    ];
    Widget tile(Reply reply) {
      final isPinned = pins.contains(reply.slot);
      return ListTile(
        contentPadding: const .symmetric(horizontal: 16, vertical: 4),
        title: Text(
          reply.name.isEmpty ? reply.filled : reply.name,
          maxLines: 3,
          overflow: .ellipsis,
        ),
        subtitle: reply.name.isEmpty ? null : Text(reply.filled, maxLines: 2, overflow: .ellipsis),
        onTap: () => Navigator.pop(context, reply.filled),
        onLongPress: () => showActions(
          context,
          reply.title,
          [
            (
              isPinned ? LucideIcons.pinOff : LucideIcons.pin,
              isPinned ? 'Unpin from this channel' : 'Pin to this channel',
              () => core.pinReply(channelId, reply.slot, pin: !isPinned),
            ),
            (LucideIcons.pencil, 'Edit', () => open(reply)),
          ],
          last: ('Delete', () => _delete(context, reply)),
        ),
      );
    }

    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Saved replies'),
        bottom: const BarLine(),
        actions: [BarButton('New', onPressed: open)],
      ),
      body: replies.isEmpty
          ? const EmptyNote('Keep what you write often, and add it to a message from here.')
          : ListView(
              padding: rowsPadding(context),
              children: [
                if (pinned.isNotEmpty) ...[
                  const ListHeading('For this channel'),
                  for (final reply in pinned) tile(reply),
                  if (rest.isNotEmpty) const ListHeading('Others'),
                ],
                for (final reply in rest) tile(reply),
              ],
            ),
    );
  }

  Future<void> _delete(BuildContext context, Reply reply) async {
    final account = Core.read(context).account;
    final sure = await confirm(
      context,
      title: 'Delete this reply?',
      text: 'It goes from all your devices. Messages you sent with it stay.',
      action: 'Delete',
    );
    if (sure) rust.deleteReply(account: account, slot: reply.slot);
  }
}

/// Changes a saved reply, or makes a new one, which starts with what is
/// [written].
class const ReplyScreen(final Reply? reply, {super.key, required final String written})
    extends StatefulWidget {
  @override
  State<ReplyScreen> createState() => _ReplyScreenState();
}

class _ReplyScreenState extends State<ReplyScreen> with ForAccount {
  late final _name = TextEditingController(text: widget.reply?.name);
  late final _text = TextEditingController(text: widget.reply?.text ?? widget.written);
  String? _problem;

  @override
  void dispose() {
    _name.dispose();
    _text.dispose();
    super.dispose();
  }

  void _save() {
    if (!mayGo('Save it again.')) return;
    final problem = rust.saveReply(
      account: account,
      slot: widget.reply?.slot,
      name: _name.text,
      text: _text.text,
    );
    if (problem == null) return Navigator.pop(context);
    setState(() => _problem = problem);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _text,
    builder: (context, _) => Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.reply == null ? 'New reply' : 'Edit reply'),
        bottom: const BarLine(),
        actions: [BarButton('Save', onPressed: _text.text.trim().isEmpty ? null : _save)],
      ),
      body: ListView(
        padding: pagePadding(context),
        children: [
          LabeledField(
            label: 'Reply',
            controller: _text,
            autofocus: true,
            sentences: true,
            long: true,
            problem: _problem,
            note: '{name}, {channel} and {date} are filled in when you use it.',
            onChanged: (_) {
              if (_problem != null) setState(() => _problem = null);
            },
          ),
          const SizedBox(height: 16),
          LabeledField(label: 'Name (optional)', controller: _name, sentences: true, action: .done),
        ],
      ),
    ),
  );
}
