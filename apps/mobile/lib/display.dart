import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// How names, times, messages and channels show. The server keeps it, so it is
/// the same on the user's other devices.
class const DisplayScreen({super.key}) extends StatefulWidget {
  @override
  State<DisplayScreen> createState() => _DisplayScreenState();
}

class _DisplayScreenState extends State<DisplayScreen> {
  /// As last known: when the session ends, this is still there to slide away.
  late Me _me;

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final me = _me = core.me ?? _me;
    final display = me.display;
    // Without a connection the server would not hear of a change.
    ValueChanged<T>? change<T>(DisplayChange Function(T) to) =>
        core.online ? (value) => rust.changeDisplay(change: to(value)) : null;
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Display'), bottom: const BarLine()),
      body: Column(
        children: [
          // Says why nothing here can be changed, while it cannot.
          const OfflineNote(),
          Expanded(
            child: ListView(
              padding: rowsPadding(context),
              children: [
                const ListHeading('Names and times'),
                if (display.names case final names?)
                  _Choice(
                    LucideIcons.userRound,
                    'Show names as',
                    value: names,
                    choices: const [
                      (NameStyle.nickname, 'Nickname'),
                      (NameStyle.fullName, 'Full name'),
                      (NameStyle.username, 'Username'),
                    ],
                    onChanged: change(DisplayChange.names),
                  ),
                _Choice(
                  LucideIcons.clock,
                  'Clock',
                  value: display.clock,
                  choices: const [
                    (Clock.phone, 'Same as phone'),
                    (Clock.hours12, '12-hour'),
                    (Clock.hours24, '24-hour'),
                  ],
                  onChanged: change(DisplayChange.clock),
                ),
                Kept(
                  value: me.zone.picked,
                  onChanged: (zone) => rust.changeZone(zone: zone),
                  builder: (picked, change) => SettingRow(
                    LucideIcons.globe,
                    'Time zone',
                    value: picked == null ? 'Same as phone' : zoneName(picked),
                    onTap: !core.online
                        ? null
                        : () async {
                            final zones = await rust.zones();
                            if (!context.mounted) return;
                            final chosen = await Navigator.push(
                              context,
                              MaterialPageRoute<(String?,)>(
                                builder: (_) => ZoneScreen(zones, me.zone.phone, chosen: picked),
                              ),
                            );
                            if (chosen case (final zone,)) change(zone);
                          },
                  ),
                ),
                const Divider(),
                const ListHeading('Messages'),
                if (display.mayChooseThreads)
                  Setting(
                    icon: LucideIcons.messagesSquare,
                    title: 'Collapsed reply threads',
                    about: 'Replies stay in their thread instead of the channel.',
                    value: display.threads,
                    onChanged: change(DisplayChange.threads),
                  ),
                if (display.linkPreviews case final previews?) ...[
                  Setting(
                    icon: LucideIcons.link,
                    title: 'Website link previews',
                    about: 'A card with the title and picture of a linked page.',
                    value: previews,
                    onChanged: change(DisplayChange.linkPreviews),
                  ),
                  Setting(
                    icon: LucideIcons.chevronsDownUp,
                    title: 'Collapse link previews',
                    about: 'Previews start closed. A tap opens them.',
                    value: display.collapsePreviews,
                    // There is nothing to close without previews.
                    onChanged: previews ? change(DisplayChange.collapsePreviews) : null,
                  ),
                ],
                Setting(
                  icon: LucideIcons.smile,
                  title: 'Emoticons as emoji',
                  about: 'Show :) as 🙂 and <3 as ❤️.',
                  value: display.emoticons,
                  onChanged: change(DisplayChange.emoticons),
                ),
                Setting(
                  icon: LucideIcons.logIn,
                  title: 'Join and leave messages',
                  about: 'When people join or leave a channel. Yours always show.',
                  value: display.joins,
                  onChanged: change(DisplayChange.joins),
                ),
                const Divider(),
                const ListHeading('Home'),
                Setting(
                  icon: LucideIcons.listFilter,
                  title: 'Group unread channels',
                  about: 'Unread channels gather at the top.',
                  value: display.groupUnreads,
                  onChanged: change(DisplayChange.groupUnreads),
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

/// `America/New York`.
String zoneName(String zone) => zone.replaceAll('_', ' ');

/// Asks for the time zone others see the user in. It gives null in a record
/// for the [phone]'s own.
class const ZoneScreen(
  final List<String> zones,
  final String? phone, {
  super.key,
  required final String? chosen,
}) extends StatefulWidget {
  @override
  State<ZoneScreen> createState() => _ZoneScreenState();
}

class _ZoneScreenState extends State<ZoneScreen> {
  String _filter = '';

  @override
  Widget build(BuildContext context) {
    final ZoneScreen(:zones, :phone, :chosen) = widget;
    Widget row(String? zone, String label) => ListTile(
      minTileHeight: 52,
      selected: zone == chosen,
      title: Text(label, style: TextTheme.of(context).bodyLarge),
      trailing: zone == chosen ? const Icon(LucideIcons.check, size: 20) : null,
      onTap: () => Navigator.pop(context, (zone,)),
    );
    final found = [
      for (final zone in zones)
        if (zoneName(zone).toLowerCase().contains(_filter)) zone,
    ];
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Time zone')),
      body: Column(
        children: [
          SearchBox(
            'Search time zones',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Expanded(
            child: found.isEmpty
                ? const EmptyNote('No time zone has that name. Try a large city near you.')
                : ListView(
                    keyboardDismissBehavior: .onDrag,
                    padding: rowsPadding(context),
                    children: [
                      if (_filter.isEmpty)
                        row(
                          null,
                          phone == null ? 'Same as phone' : 'Same as phone (${zoneName(phone)})',
                        ),
                      for (final zone in found) row(zone, zoneName(zone)),
                    ],
                  ),
          ),
        ],
      ),
    );
  }
}

/// A setting that is one of a few things.
class const _Choice<T>(
  final IconData icon,
  final String label, {
  required final T value,
  required final List<(T, String)> choices,

  /// Null when it cannot be changed now.
  required final ValueChanged<T>? onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Kept<T>(
    value: value,
    onChanged: (value) => onChanged?.call(value),
    builder: (value, change) => SettingRow(
      icon,
      label,
      value: choices.firstWhere((choice) => choice.$1 == value).$2,
      onTap: onChanged == null
          ? null
          : () async {
              final picked = await pickOne(context, title: label, choices: choices, chosen: value);
              if (picked != null) change(picked);
            },
    ),
  );
}

/// Shows times below it as the user wants them: what they chose for all of
/// Mattermost's apps, or else as the phone is set.
class const ClockChoice({super.key, required final Widget child}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    return MediaQuery(
      data: switch (Core.of(context).me?.display.clock) {
        .hours12 => media.copyWith(alwaysUse24HourFormat: false),
        .hours24 => media.copyWith(alwaysUse24HourFormat: true),
        .phone || null => media,
      },
      child: child,
    );
  }
}
