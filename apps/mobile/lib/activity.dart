import 'package:flutter/foundation.dart' show mergeSort;
import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'forward.dart';
import 'message.dart';
import 'parts.dart';
import 'priority.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/choices.dart' as choices;
import 'src/rust/api/choices.dart' show Aside;
import 'src/rust/api/rows.dart';

enum const _Filter(final String label, final String none) {
  all('All', 'Mentions and replies will be listed here.'),
  mentions('Mentions', 'Nobody has mentioned you yet.'),
  threads('Threads', 'Threads you follow will be listed here.');

  bool shows(ActivityRow row) => switch (this) {
    all => !row.done,
    mentions => row.kind == .mention,
    threads => row.inThread,
  };
}

/// Mentions and threads, newest first but for pinned [threads], with [more] at
/// the end while there are older ones. Those put aside or done wait behind a
/// line.
class const ActivityList(
  final List<ActivityRow> rows, {
  super.key,
  final MoreRow? more,
  final bool threads = false,
}) extends StatefulWidget {
  @override
  State<ActivityList> createState() => _ActivityListState();
}

class _ActivityListState extends State<ActivityList> {
  final _open = <_Fold>{};

  @override
  Widget build(BuildContext context) {
    final folds = [
      for (final fold in _Fold.values)
        if (widget.rows.where(fold.has).length case final count when count > 0) (fold, count),
    ];
    final rows = [
      for (final row in widget.rows)
        if (_Fold.values.every((fold) => _open.contains(fold) || !fold.has(row))) row,
    ];
    if (widget.threads) {
      mergeSort(rows, compare: (a, b) => (b.pinnedAt ?? 0).compareTo(a.pinnedAt ?? 0));
    }
    return PullToCatchUp(
      child: ListView.separated(
        physics: const AlwaysScrollableScrollPhysics(),
        padding: rowsPadding(context),
        itemCount: folds.length + rows.length + (widget.more == null ? 0 : 1),
        separatorBuilder: (_, _) => const Divider(),
        itemBuilder: (context, index) => switch (index - folds.length) {
          < 0 => _fold(folds[index]),
          final at when at < rows.length => ActivityTile(
            rows[at],
            onHold: () => _showMenu(context, rows[at]),
          ),
          _ => widget.more,
        },
      ),
    );
  }

  Widget _fold((_Fold, int) line) {
    final (fold, count) = line;
    final open = _open.contains(fold);
    return SheetAction(
      fold.icon,
      '$count ${fold.label}',
      trailing: Icon(open ? LucideIcons.chevronUp : LucideIcons.chevronDown, size: 16),
      onTap: () => setState(() => open ? _open.remove(fold) : _open.add(fold)),
    );
  }
}

/// What is not in the way of the rest until the user asks for it.
enum const _Fold(final IconData icon, final String label) {
  snoozed(LucideIcons.alarmClock, 'snoozed'),
  done(LucideIcons.check, 'done');

  bool has(ActivityRow row) => switch (this) {
    snoozed => row.snoozedUntil != null,
    done => row.done,
  };
}

/// What can be done with a mention or a thread, besides opening it.
Future<void> _showMenu(BuildContext context, ActivityRow row) {
  context = lasting(context);
  final mention = row.kind == .mention;
  final core = Core.read(context);
  final account = core.account;
  final (what, id) = mention ? (Aside.mention, row.postId) : (Aside.thread, row.rootId);

  Future<void> snooze() async {
    final until = await pickLater(context, title: 'Snooze until');
    // Another account can open while this shows.
    if (until != null && core.account == account) {
      await choices.snooze(what: what, id: id, until: until.millisecondsSinceEpoch);
    }
  }

  void finish() {
    choices.finishMention(postId: id, done: true);
    ScaffoldMessenger.of(context)
      ..hideCurrentSnackBar()
      ..showSnackBar(
        SnackBar(
          content: const Text('Marked as done'),
          persist: false,
          action: SnackBarAction(
            label: 'Undo',
            onPressed: () {
              if (core.account == account) choices.finishMention(postId: id, done: false);
            },
          ),
        ),
      );
  }

  final pinned = row.pinnedAt != null;
  return showActions(context, mention ? 'Mention' : 'Thread', [
    if (row.rootId.isNotEmpty)
      (
        LucideIcons.cornerUpLeft,
        'Open in channel',
        () => openConversation(context, row.channel, showing: row.rootId),
      ),
    if (row.done)
      (LucideIcons.undo2, 'Mark as to do', () => choices.finishMention(postId: id, done: false))
    else ...[
      if (mention) (LucideIcons.check, 'Mark as done', finish),
      if (row.snoozedUntil == null)
        (LucideIcons.alarmClock, 'Snooze', snooze)
      else
        (LucideIcons.alarmClockOff, 'Bring back now', () => choices.snooze(what: what, id: id)),
    ],
    if (!mention) ...[
      if (row.unread)
        (LucideIcons.checkCheck, 'Mark as read', () => rust.readThread(rootId: id))
      else
        (LucideIcons.mail, 'Mark as unread', () => rust.unreadThread(rootId: id)),
      (
        pinned ? LucideIcons.pinOff : LucideIcons.pin,
        pinned ? 'Unpin' : 'Pin to top',
        () => choices.pinThread(rootId: id, pin: !pinned),
      ),
      (LucideIcons.bellOff, 'Unfollow thread', () => followThread(context, id, follow: false)),
    ],
  ]);
}

/// Follows a thread or a message, or stops, and says so: where it was chosen
/// nothing else shows it.
void followThread(BuildContext context, String rootId, {required bool follow}) {
  rust.followThread(rootId: rootId, follow: follow);
  final core = Core.read(context);
  final account = core.account;
  ScaffoldMessenger.of(context)
    ..hideCurrentSnackBar()
    ..showSnackBar(
      SnackBar(
        content: Text(follow ? 'Following. New replies show in Activity.' : 'No longer following'),
        persist: false,
        action: SnackBarAction(
          label: 'Undo',
          onPressed: () {
            if (core.account == account) rust.followThread(rootId: rootId, follow: !follow);
          },
        ),
      ),
    );
}

/// What can be done with a message in a list of found or pinned ones, without
/// opening it. [unpins] when it is one of those pinned in its channel.
Future<void> showFoundMenu(BuildContext context, ActivityRow row, {bool unpins = false}) {
  context = lasting(context);
  final core = Core.read(context);
  final saved = core.saved?.any((other) => other.postId == row.postId) ?? false;
  final channel = row.channel;
  return showActions(context, 'Message', [
    (LucideIcons.forward, 'Forward', () => forwardMessage(context, row.postId)),
    (
      saved ? LucideIcons.bookmarkMinus : LucideIcons.bookmark,
      saved ? 'Remove from saved' : 'Save message',
      () => rust.setSaved(postId: row.postId, saved: !saved),
    ),
    (
      LucideIcons.link,
      'Copy link',
      () {
        Clipboard.setData(ClipboardData(text: rust.linkTo(postId: row.postId)));
        say(context, 'Link copied');
      },
    ),
    if (row.rootId.isNotEmpty)
      (
        LucideIcons.cornerUpLeft,
        'Open in channel',
        () => openConversation(context, channel, showing: row.rootId),
      ),
    if (unpins && (core.about[channel.id]?.canPost ?? true))
      (
        LucideIcons.pinOff,
        'Unpin from channel',
        () => rust.setPinned(postId: row.postId, pinned: false),
      ),
  ]);
}

/// Asks for older threads, while there are any.
MoreRow? olderThreads(MattyCore core) => core.olderThreads
    ? MoreRow(
        key: ValueKey(core.activity.where((row) => row.inThread).length),
        failed: core.olderThreadsFailed,
        onMore: rust.loadOlderThreads,
      )
    : null;

/// Asks for older mentions, while there are any. Not every message found is
/// listed, so its key is the moment they end.
MoreRow? _olderMentions(MattyCore core) => switch (core.mentionsFrom) {
  null => null,
  final from => MoreRow(
    key: ValueKey(from),
    failed: core.olderMentionsFailed,
    onMore: rust.loadOlderMentions,
  ),
};

/// Asks for both.
MoreRow? _olderOfAll(MattyCore core) => switch (core.allFrom) {
  null => null,
  final from => MoreRow(
    key: ValueKey(from),
    failed: core.olderThreadsFailed || core.olderMentionsFailed,
    onMore: () {
      if (core.olderThreads) rust.loadOlderThreads();
      if (core.mentionsFrom != null) rust.loadOlderMentions();
    },
  ),
};

/// Mentions of the user, and the threads they follow.
class const ActivityTab({super.key}) extends StatefulWidget {
  @override
  State<ActivityTab> createState() => _ActivityTabState();
}

class _ActivityTabState extends State<ActivityTab> {
  _Filter _filter = .all;

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    final core = Core.of(context);
    // There is nothing to narrow without threads.
    final threads = core.me?.display.threads ?? true;
    final filter = threads ? _filter : _Filter.mentions;
    // Until both are loaded further back, a row from before that would have
    // others come above it.
    final from = filter == .all ? core.allFrom ?? 0 : 0;
    final rows = [
      for (final row in core.activity)
        if (filter.shows(row) && row.at >= from) row,
    ];
    final more = switch (filter) {
      .all => _olderOfAll(core),
      .mentions => _olderMentions(core),
      .threads => olderThreads(core),
    };
    return Screen(
      appBar: AppBar(title: Text('Activity', style: text.headlineMedium)),
      body: Column(
        children: [
          if (threads)
            Padding(
              padding: const .fromLTRB(16, 0, 16, 8),
              child: ChoiceBar(
                _filter,
                choices: {for (final filter in _Filter.values) filter: filter.label},
                onChanged: (filter) => setState(() => _filter = filter),
              ),
            ),
          const Divider(),
          Expanded(
            child: rows.isEmpty && more == null
                ? core.loading
                      ? const Center(child: CircularProgressIndicator.adaptive())
                      : EmptyPull(filter.none)
                : ActivityList(
                    rows,
                    // Each filter starts at its own top.
                    key: ValueKey(filter),
                    more: more,
                    threads: filter == .threads,
                  ),
          ),
        ],
      ),
    );
  }
}

class const ActivityTile(final ActivityRow row, {super.key, final VoidCallback? onHold})
    extends StatelessWidget {
  String get _what {
    final who = row.mine ? 'You' : row.firstName;
    final where = switch (row.channel.kind) {
      .direct => 'a direct message',
      .group => 'a group message',
      _ => listedName(row.channel),
    };
    return switch (row.kind) {
      .mention => '$who mentioned you in $where',
      .replyToMe when !row.mine => '$who replied to you in $where',
      .replyToMe || .reply => '$who replied in $where',
      .thread => '$who started a thread in $where',
      .message => '${row.mine ? 'You' : row.author} in $where',
    };
  }

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    return Semantics(
      button: true,
      label: row.unread ? 'Unread' : null,
      child: InkWell(
        onLongPress: onHold,
        onTap: () => openConversation(
          context,
          row.channel,
          rootId: row.rootId,
          showing: switch (row.kind) {
            .message || .mention => row.postId,
            _ => '',
          },
        ),
        child: Padding(
          padding: const .symmetric(horizontal: 16, vertical: 12),
          child: Row(
            crossAxisAlignment: .start,
            spacing: 12,
            children: [
              Avatar(userId: row.userId, name: row.author, webhook: row.webhook, size: 40),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Row(
                      crossAxisAlignment: .baseline,
                      textBaseline: .alphabetic,
                      spacing: 8,
                      children: [
                        Expanded(
                          child: Text.rich(
                            TextSpan(
                              children: [
                                if (row.bot) BotTag.span,
                                TextSpan(text: _what),
                              ],
                            ),
                            maxLines: 2,
                            overflow: .ellipsis,
                            style: text.labelLarge!.copyWith(
                              fontWeight: row.unread ? .w600 : .w400,
                              color: row.unread ? null : colors.onSurfaceVariant,
                            ),
                          ),
                        ),
                        // A date with its year takes two lines when text is large.
                        ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 120),
                          child: Text(Moment(row.at).short(context), textAlign: .end, style: quiet),
                        ),
                      ],
                    ),
                    if (row.done && row.kind == .mention) const _Mark(LucideIcons.check, 'Done'),
                    if (row.snoozedUntil case final until?)
                      _Mark(LucideIcons.alarmClock, 'Until ${Moment(until).until(context)}'),
                    if (row.due case final due? when !row.done) _Due(due),
                    if (row.pinnedAt != null) const _Mark(LucideIcons.pin, 'Pinned to top'),
                    if (row.autoReply) const AutoReplyTag(),
                    if (row.priority case final priority?) PriorityTag.of(priority),
                    if (row.spans.isEmpty)
                      Text('Attachment', style: text.bodyLarge)
                    else
                      DefaultTextStyle.merge(
                        style: text.bodyLarge,
                        child: SpanText(row.spans, maxLines: 3),
                      ),
                    if (row.replies > 0)
                      _Mark(LucideIcons.messageSquareText, switch ((row.replies, row.newReplies)) {
                        (1, 0) => '1 reply',
                        (final all, 0) => '$all replies',
                        (1, _) => '1 new reply',
                        (final all, final unread) => '$all replies, $unread new',
                      }),
                    if (row.note.isNotEmpty) _Mark(LucideIcons.stickyNote, row.note),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// The day something is to be done by, which stands out once it has passed.
class const _Due(final String day) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => _Mark(
    LucideIcons.calendar,
    'Do by ${dayName(context, day)}',
    late: day.compareTo(dayCode(DateTime.now())) < 0,
  );
}

/// Something of the user's own about a row, in small print.
class const _Mark(final IconData icon, final String label, {final bool late = false})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final quiet = TextTheme.of(context).bodySmall!.copyWith(
      color: late ? ColorScheme.of(context).error : ColorScheme.of(context).onSurfaceVariant,
    );
    return Padding(
      padding: const .only(top: 4),
      child: Row(
        crossAxisAlignment: .start,
        spacing: 8,
        children: [
          LineIcon(icon, style: quiet),
          // Its color says so to who sees it.
          Expanded(
            child: Text(label, semanticsLabel: late ? 'Late, $label' : null, style: quiet),
          ),
        ],
      ),
    );
  }
}
