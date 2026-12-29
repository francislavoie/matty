import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Opens what a channel notifies the user's phones about.
void openChannelNotify(BuildContext context, ChannelRow channel) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => ChannelNotifyScreen(channel)));

/// Which messages notify, in words.
String notifyName(NotifyLevel level) => switch (level) {
  .all => 'All new messages',
  .mentions => 'Mentions and direct messages',
  .nothing => 'Nothing',
};

/// What a channel notifies the user's phones about.
class const ChannelNotifyScreen(final ChannelRow channel, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final row = core.latest(channel);
    final notify = core.about[row.id]?.notify;
    // Without threads, a reply is a message like any other.
    final threads = core.me?.display.threads ?? true;

    /// Changes one thing, unless the channel is muted: then nothing counts.
    ValueChanged<T>? change<T>(NotifyChange Function(T) to) => row.muted || notify == null
        ? null
        : (value) => rust.changeChannelNotify(channelId: row.id, change: to(value));

    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Notifications'), bottom: const BarLine()),
      body: ListView(
        padding: rowsPadding(context),
        children: [
          if (row.muted)
            const Padding(
              padding: .fromLTRB(16, 16, 16, 0),
              child: Note('This channel is muted. These settings are off until you unmute it.'),
            ),
          const ListHeading('Notify my phone about'),
          Kept<NotifyLevel?>(
            value: notify?.level,
            onChanged: (level) => change(NotifyChange.level)?.call(level),
            builder: (chosen, choose) => Column(
              children: [
                for (final level in [null, ...NotifyLevel.values])
                  ListTile(
                    minTileHeight: 52,
                    enabled: !row.muted && notify != null,
                    selected: notify != null && level == chosen,
                    title: Text(
                      level == null
                          ? 'My default (${notifyName(notify?.usual ?? .mentions)})'
                          : notifyName(level),
                    ),
                    trailing: notify != null && level == chosen
                        ? const Icon(LucideIcons.check, size: 20)
                        : null,
                    onTap: () => choose(level),
                  ),
              ],
            ),
          ),
          const Divider(),
          Setting(
            icon: LucideIcons.atSign,
            title: 'Ignore @channel, @here and @all',
            about: 'They do not count as mentions here.',
            value: notify?.ignoreEveryone ?? false,
            onChanged: change(NotifyChange.ignoreEveryone),
          ),
          if (threads)
            Setting(
              icon: LucideIcons.messagesSquare,
              title: 'Follow all new threads',
              about: 'New threads here show in Threads.',
              value: notify?.followThreads ?? false,
              onChanged: change(NotifyChange.followThreads),
            ),
          SettingRow(
            LucideIcons.highlighter,
            'Words to highlight here',
            value: switch (core.about[row.id]?.words) {
              null || [] => 'None',
              final words => words.join(', '),
            },
            onTap: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => ChannelWordsScreen(row)),
            ),
          ),
          // Last, so that nothing moves when it comes or goes.
          if (threads && (notify?.level ?? notify?.usual) == .mentions)
            Setting(
              icon: LucideIcons.reply,
              title: 'Replies in threads I follow',
              about: 'Every reply, not only mentions.',
              value: notify!.replies,
              onChanged: change(NotifyChange.replies),
            ),
        ],
      ),
    );
  }
}

/// Words that are marked in one channel's messages.
class const ChannelWordsScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<ChannelWordsScreen> createState() => _ChannelWordsScreenState();
}

class _ChannelWordsScreenState extends State<ChannelWordsScreen> {
  final _word = TextEditingController();

  @override
  void dispose() {
    _word.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final id = widget.channel.id;
    final words = core.about[id]?.words ?? const [];
    void add() {
      if (_word.text.trim().isEmpty) return;
      core.setChannelWords(id, [...words, _word.text]);
      _word.clear();
    }

    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Words to highlight'),
        bottom: const BarLine(),
      ),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: rowsPadding(context),
        children: [
          const RowsNote(
            'They stand out in messages here, on this phone only. They do not notify you: add a '
            'keyword under You, Notifications for that.',
          ),
          for (final word in words)
            ListTile(
              minTileHeight: 52,
              contentPadding: const .only(left: 16, right: 4),
              title: Text(word),
              trailing: IconButton(
                tooltip: 'Remove $word',
                onPressed: () => core.setChannelWords(id, [
                  for (final other in words)
                    if (other != word) other,
                ]),
                icon: const Icon(LucideIcons.x, size: 20),
              ),
            ),
          Padding(
            padding: const .fromLTRB(16, 16, 16, 0),
            child: LabeledField(
              label: 'Add a word',
              controller: _word,
              action: .done,
              onSubmitted: add,
              end: IconButton(
                tooltip: 'Add word',
                onPressed: add,
                icon: const Icon(LucideIcons.plus, size: 20),
              ),
            ),
          ),
        ],
      ),
    );
  }
}
