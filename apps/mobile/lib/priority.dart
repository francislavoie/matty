import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/suggestions.dart';

const _standard = SendPriority(ack: false, persistent: false);

String _name(Priority? level) => switch (level) {
  null => 'Standard',
  .important => 'Important',
  .urgent => 'Urgent',
};

/// How a message is marked, the same wherever it shows: ⚠ Urgent.
class const PriorityTag(
  final Priority? level, {
  super.key,
  final bool ack = false,
  final bool persistent = false,
}) extends StatelessWidget {
  PriorityTag.of(SendPriority chosen, {Key? key})
    : this(chosen.level, key: key, ack: chosen.ack, persistent: chosen.persistent);

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final color = level == .urgent ? colors.error : colors.primary;
    return Row(
      mainAxisSize: .min,
      spacing: 8,
      children: [
        Icon(
          switch (level) {
            null => LucideIcons.circleCheck,
            .important => LucideIcons.circleAlert,
            .urgent => LucideIcons.triangleAlert,
          },
          size: 14,
          color: color,
        ),
        Flexible(
          child: Text(
            [
              if (level != null) _name(level),
              if (ack) 'Acknowledgement requested',
              if (persistent) 'Keeps notifying',
            ].join(' · '),
            maxLines: 2,
            overflow: .ellipsis,
            style: TextTheme.of(context).bodySmall!.copyWith(fontWeight: .w600, color: color),
          ),
        ),
      ],
    );
  }
}

/// Asks how the message being written in a channel is marked.
Future<void> choosePriority(BuildContext context, String channelId) async {
  final core = Core.read(context);
  final chosen = await openSheet<SendPriority>(
    context,
    (_) => _PrioritySheet(
      core.priorities[channelId] ?? _standard,
      asksAck: core.me?.canAskAck ?? false,
    ),
  );
  if (chosen != null && context.mounted) {
    core.prioritize(channelId, chosen == _standard ? null : chosen);
  }
}

class const _PrioritySheet(final SendPriority chosen, {required final bool asksAck})
    extends StatefulWidget {
  @override
  State<_PrioritySheet> createState() => _PrioritySheetState();
}

class _PrioritySheetState extends State<_PrioritySheet> {
  late Priority? _chosen = widget.chosen.level;
  late bool _ack = widget.chosen.ack;
  late bool _persistent = widget.chosen.persistent;
  final _every = notifiesEvery();

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return SheetRows([
      const SheetTitle('Message priority'),
      for (final level in [null, ...Priority.values])
        ListTile(
          minTileHeight: 52,

          selected: level == _chosen,
          title: Text(_name(level), style: text.bodyLarge),
          trailing: level == _chosen ? const Icon(LucideIcons.check, size: 20) : null,
          onTap: () => setState(() => _chosen = level),
        ),
      if (widget.asksAck || _every != null) const Divider(),
      if (widget.asksAck)
        SwitchListTile.adaptive(
          value: _ack,
          onChanged: (ack) => setState(() => _ack = ack),
          title: const Text('Request acknowledgement'),
          subtitle: const Text('Those who read it can say that they have.'),
        ),
      if (_every case final every?)
        SwitchListTile.adaptive(
          value: _persistent && _chosen == .urgent,
          onChanged: _chosen == .urgent
              ? (persistent) => setState(() => _persistent = persistent)
              : null,
          title: const Text('Keep notifying'),
          subtitle: Text(
            'For urgent messages. Notifies people every '
            '${every == 1 ? 'minute' : '$every minutes'} until they acknowledge it or reply.',
          ),
        ),
      SheetButton(
        'Done',
        onPressed: () => Navigator.pop(
          context,
          SendPriority(level: _chosen, ack: _ack, persistent: _persistent && _chosen == .urgent),
        ),
      ),
    ]);
  }
}

/// Above the message being written in a channel: how it is marked, to change it
/// or take it off.
class const ChosenPriority(final String channelId, final SendPriority priority, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    return Row(
      children: [
        Expanded(
          child: Semantics(
            button: true,
            child: InkWell(
              onTap: () => choosePriority(context, channelId),
              child: ConstrainedBox(
                constraints: const BoxConstraints(minHeight: 44),
                child: Padding(
                  padding: const .only(left: 10),
                  child: Align(
                    alignment: .centerLeft,
                    heightFactor: 1,
                    child: PriorityTag.of(priority),
                  ),
                ),
              ),
            ),
          ),
        ),
        IconButton(
          tooltip: 'Remove priority',
          onPressed: () => Core.read(context).prioritize(channelId, null),
          icon: Icon(LucideIcons.x, size: 20, color: ColorScheme.of(context).onSurfaceVariant),
        ),
      ],
    );
  }
}
