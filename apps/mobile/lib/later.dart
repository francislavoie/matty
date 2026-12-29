import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'form.dart';
import 'lists.dart';
import 'parts.dart';
import 'priority.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';
import 'theme.dart';

/// Asks when a new message is sent, and whether again in the weeks after. Gives
/// each time.
Future<List<DateTime>?> pickSendTimes(BuildContext context) async {
  final chosen = await openSheet<(DateTime?, int)>(context, (_) => const _SendTimesSheet());
  if (chosen == null || !context.mounted) return null;
  final (time, weeks) = chosen;
  final at = time ?? await pickTime(context, title: _title);
  if (at == null) return null;
  // The same time of day, also when the clocks change.
  return [
    at,
    for (var week = 1; week < weeks; week++)
      DateTime(at.year, at.month, at.day + 7 * week, at.hour, at.minute),
  ];
}

const _title = 'Send later';

class const _SendTimesSheet() extends StatefulWidget {
  @override
  State<_SendTimesSheet> createState() => _SendTimesSheetState();
}

class _SendTimesSheetState extends State<_SendTimesSheet> {
  int _weeks = 1;

  static String _name(int weeks) => weeks == 1 ? 'Once' : 'Every week, $weeks times';

  Future<void> _repeat() async {
    final weeks = await pickOne(
      context,
      title: 'Repeat',
      choices: [
        for (final weeks in const [1, 2, 3, 4, 6, 8]) (weeks, _name(weeks)),
      ],
      chosen: _weeks,
    );
    if (weeks != null && mounted) setState(() => _weeks = weeks);
  }

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    final colors = ColorScheme.of(context);
    final times = sendTimes(
      DateTime.now(),
      (at) => Moment(at.millisecondsSinceEpoch).time(context),
    );
    return SheetRows([
      const SheetTitle(_title),
      for (final (at, label) in [...times, (null, 'Another time')])
        ListTile(
          minTileHeight: 52,
          title: Text(label, style: text.bodyLarge),
          onTap: () => Navigator.pop(context, (at, _weeks)),
        ),
      const Divider(),
      ListTile(
        minTileHeight: 52,
        horizontalTitleGap: 8,
        // The value goes below its label when both do not fit.
        title: Wrap(
          alignment: .spaceBetween,
          crossAxisAlignment: .center,
          spacing: 12,
          children: [
            Text('Repeat', style: text.bodyLarge),
            Text(_name(_weeks), style: text.bodyMedium!.copyWith(color: colors.onSurfaceVariant)),
          ],
        ),
        trailing: Icon(LucideIcons.chevronRight, size: 16, color: colors.onSurfaceVariant),
        onTap: _repeat,
      ),
    ]);
  }
}

/// Asks when a message is sent: today, tomorrow or on Monday, or another time.
/// The wheels for that begin at [start].
Future<DateTime?> pickSendTime(BuildContext context, {DateTime? start}) => pickMoment(
  context,
  title: _title,
  choices: sendTimes(DateTime.now(), (at) => Moment(at.millisecondsSinceEpoch).time(context)),
  start: start,
);

/// The times offered to send a message at, as on the desktop: in an hour, at
/// 13:00 and 17:00 while those are half an hour away, and the next morning and
/// Monday at 9:00.
List<(DateTime, String)> sendTimes(DateTime now, String Function(DateTime at) clock) {
  DateTime day(int days, int hour) => DateTime(now.year, now.month, now.day + days, hour);
  // Rounded up to five minutes.
  const five = 5 * Duration.millisecondsPerMinute;
  final hour = DateTime.fromMillisecondsSinceEpoch(
    (now.add(const Duration(hours: 1)).millisecondsSinceEpoch / five).ceil() * five,
  );
  final monday = day(8 - now.weekday, 9);
  return [
    (hour, 'In 1 hour (${clock(hour)})'),
    for (final at in [day(0, 13), day(0, 17)])
      if (at != hour && at.difference(now) >= const Duration(minutes: 30))
        (at, 'Today at ${clock(at)}'),
    (day(1, 9), 'Tomorrow at ${clock(day(1, 9))}'),
    if (now.weekday != DateTime.sunday)
      (monday, '${now.weekday == DateTime.monday ? 'Next Monday' : 'Monday'} at ${clock(monday)}'),
  ];
}

/// Above the box to write in: what the server sends there later. It leads to
/// the list of all of them.
class const ScheduledLine(final List<ScheduledRow> rows, {super.key, required final bool isThread})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (rows.isEmpty) return const SizedBox.shrink();
    final colors = ColorScheme.of(context);
    final failed = rows.where((row) => row.problem != null).length;
    return Semantics(
      button: true,
      child: InkWell(
        onTap: () => Navigator.push(
          context,
          MaterialPageRoute<void>(builder: (_) => const DraftsScreen(scheduled: true)),
        ),
        child: Container(
          constraints: const BoxConstraints(minHeight: 44),
          padding: const .symmetric(horizontal: 16, vertical: 8),
          decoration: BoxDecoration(border: Border(top: Divider.createBorderSide(context))),
          child: Row(
            spacing: 8,
            children: [
              Icon(LucideIcons.calendarClock, size: 16, color: colors.onSurfaceVariant),
              Expanded(
                child: Text(
                  switch (rows) {
                    _ when failed == 1 => 'A scheduled message was not sent.',
                    _ when failed > 1 => '$failed scheduled messages were not sent.',
                    [final row] => 'Message scheduled for ${Moment(row.at).coming(context)}.',
                    _ =>
                      '${rows.length} scheduled messages in this ${isThread ? 'thread' : 'channel'}.',
                  },
                  maxLines: 2,
                  overflow: .ellipsis,
                  style: TextTheme.of(context).bodySmall!
                      .copyWith(color: failed > 0 ? colors.error : colors.onSurfaceVariant),
                ),
              ),
              Icon(LucideIcons.chevronRight, size: 16, color: colors.onSurfaceVariant),
            ],
          ),
        ),
      ),
    );
  }
}

/// Every message the server sends for the user later.
class const ScheduledList({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = Core.of(context).scheduled;
    if (rows.isEmpty) {
      return const EmptyNote(
        'To send a message later, write it and hold the send button. It waits here until then.',
      );
    }
    final colors = ColorScheme.of(context);
    return ListView.separated(
      padding: rowsPadding(context),
      itemCount: rows.length,
      separatorBuilder: (_, _) => const Divider(),
      itemBuilder: (context, index) {
        final row = rows[index];
        final color = row.problem == null ? colors.onSurfaceVariant : colors.error;
        return UnsentTile(
          key: ValueKey(row.id),
          place: _place(row),
          text: row.text,
          files: row.files,
          marks: switch (row.priority) {
            final priority? => PriorityTag.of(priority),
            null => null,
          },
          onTap: () => _showActions(context, row),
          note: Row(
            spacing: 8,
            children: [
              Icon(
                row.problem == null ? LucideIcons.calendarClock : LucideIcons.circleAlert,
                size: 16,
                color: color,
              ),
              Expanded(
                child: Text(
                  row.problem ?? 'Send ${Moment(row.at).coming(context)}',
                  style: TextTheme.of(context).bodySmall!.copyWith(color: color),
                ),
              ),
            ],
          ),
        );
      },
    );
  }
}

String _place(ScheduledRow row) => switch (row) {
  ScheduledRow(channel: null) => 'A channel you are not in',
  ScheduledRow(:final channel?, rootId: '') => channel.name,
  ScheduledRow(:final channel?) => 'Thread in ${channel.name}',
};

/// What can be done with a scheduled message.
Future<void> _showActions(BuildContext context, ScheduledRow row) {
  final screen = lasting(context);
  // Another account can open before the user is done.
  final core = Core.read(screen);
  final account = core.account;
  return showActions(
    screen,
    'Scheduled message',
    [
      if (row.channel case final channel?) ...[
        (
          LucideIcons.pencil,
          'Edit',
          () => Navigator.push(
            screen,
            MaterialPageRoute<void>(builder: (_) => EditScheduledScreen(row)),
          ),
        ),
        (
          LucideIcons.calendarClock,
          'Change time',
          () async {
            final at = await pickSendTime(screen, start: _start(row));
            if (at == null || !core.goesTo(account, 'Change it again.')) return;
            rust.changeScheduled(
              account: account,
              id: row.id,
              message: row.text,
              at: at.millisecondsSinceEpoch,
            );
          },
        ),
        (
          LucideIcons.send,
          'Send now',
          () async {
            final sure = await confirm(
              screen,
              title: 'Send now?',
              text: 'It goes to ${channel.name}.',
              action: 'Send',
              danger: false,
            );
            if (!sure || !core.goesTo(account, 'Send it again.')) return;
            rust.sendScheduledNow(account: account, id: row.id);
          },
        ),
        (
          LucideIcons.messageCircle,
          'Open conversation',
          () => openConversation(screen, channel, rootId: row.rootId),
        ),
      ],
      (
        LucideIcons.copy,
        'Copy text',
        () {
          Clipboard.setData(ClipboardData(text: row.text));
          ScaffoldMessenger.of(screen).showSnackBar(const SnackBar(content: Text('Text copied')));
        },
      ),
    ],
    last: (
      'Delete',
      () async {
        final sure = await confirm(
          screen,
          title: 'Delete scheduled message?',
          text: 'It will not be sent.',
          action: 'Delete',
        );
        if (!sure || !core.goesTo(account, 'Delete it again.')) return;
        rust.deleteScheduled(account: account, id: row.id);
      },
    ),
  );
}

DateTime _start(ScheduledRow row) => .fromMillisecondsSinceEpoch(row.at);

/// Changes what a scheduled message says, and when it is sent.
class const EditScheduledScreen(final ScheduledRow row, {super.key}) extends StatefulWidget {
  @override
  State<EditScheduledScreen> createState() => _EditScheduledScreenState();
}

class _EditScheduledScreenState extends State<EditScheduledScreen> with ForAccount {
  late final _text = TextEditingController(text: widget.row.text);
  late int _at = widget.row.at;
  late final StreamSubscription<String> _failures;
  bool _saving = false;

  bool _isSaved(MattyCore core) => core.scheduled.any(
    (row) => row.id == widget.row.id && row.text == _text.text && row.at == _at,
  );

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _failures = core.failures.stream.listen((_) {
      setState(() => _saving = false);
      core.look();
    });
  }

  @override
  void dispose() {
    _failures.cancel();
    _text.dispose();
    super.dispose();
  }

  Future<void> _pickTime() async {
    final at = await pickSendTime(context, start: .fromMillisecondsSinceEpoch(_at));
    if (at != null && mounted) setState(() => _at = at.millisecondsSinceEpoch);
  }

  Future<void> _save() async {
    final core = Core.read(context);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    if (!_isSaved(core)) {
      if (!mayGo('Change it again.')) return;
      rust.changeScheduled(account: account, id: widget.row.id, message: _text.text, at: _at);
      setState(() => _saving = true);
      await core.until(() => !mounted || !_saving || _isSaved(core), const Duration(seconds: 30));
      if (!mounted) return;
      if (!_saving || !_isSaved(core)) return setState(() => _saving = false);
    }
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final longest = Core.of(context).longestMessage;
    final passed = _at <= DateTime.now().millisecondsSinceEpoch;
    return ValueListenableBuilder(
      valueListenable: _text,
      builder: (context, value, _) {
        final length = messageLength(value.text);
        final fits = length <= longest && (length > 0 || widget.row.files.isNotEmpty);
        return Screen(
          appBar: AppBar(
            titleSpacing: 0,
            title: const Text('Edit message'),
            bottom: const BarLine(),
            actions: [BarButton('Save', onPressed: _saving || passed || !fits ? null : _save)],
          ),
          body: ListView(
            keyboardDismissBehavior: .onDrag,
            padding: rowsPadding(context),
            children: [
              Padding(
                padding: const .fromLTRB(16, 16, 16, 8),
                child: TextField(
                  controller: _text,
                  readOnly: _saving,
                  minLines: 4,
                  maxLines: null,
                  textCapitalization: .sentences,
                  decoration: const InputDecoration(
                    hintText: 'Message',
                    contentPadding: .symmetric(horizontal: 12, vertical: fieldInset),
                    border: OutlineInputBorder(
                      borderRadius: .all(.circular(10)),
                      borderSide: .none,
                    ),
                  ),
                ),
              ),
              LengthCounter(length: length, longest: longest),
              SettingRow(
                LucideIcons.calendarClock,
                'Send',
                value: Moment(_at).coming(context),
                onTap: _saving ? null : _pickTime,
              ),
              if (passed)
                const Padding(
                  padding: .symmetric(horizontal: 16),
                  child: Problem('Pick a time that is still ahead.'),
                ),
            ],
          ),
        );
      },
    );
  }
}
