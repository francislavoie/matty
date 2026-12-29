import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'form.dart';
import 'notes.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/choices.dart' as choices;
import 'src/rust/api/rows.dart';
import 'src/rust/api/sections.dart' as rust;

/// What can be done with a section of Home.
Future<void> showSectionMenu(BuildContext context, ChannelSection section) {
  context = lasting(context);
  final sections = Core.read(context).sections.where((other) => other.kept).toList();
  final at = sections.indexWhere((other) => other.id == section.id);
  final unread = section.channels.any((row) => row.unread || row.mentions > 0);
  return showActions(context, section.title, [
    if (unread)
      (
        LucideIcons.checkCheck,
        'Mark as read',
        () => rust.markRead(channelIds: [for (final row in section.channels) row.id]),
      ),
    if (section.kept) ...[
      (
        section.muted ? LucideIcons.bell : LucideIcons.bellOff,
        section.muted ? 'Unmute section' : 'Mute section',
        () => rust.muteSection(sectionId: section.id, muted: !section.muted),
      ),
      (LucideIcons.arrowDownUp, 'Sort', () => _sort(context, section)),
    ],
    if (at > 0)
      (
        LucideIcons.arrowUp,
        'Move section up',
        () => rust.moveSection(sectionId: section.id, up: true),
      ),
    if (at >= 0 && at < sections.length - 1)
      (
        LucideIcons.arrowDown,
        'Move section down',
        () => rust.moveSection(sectionId: section.id, up: false),
      ),
    (LucideIcons.folderPlus, 'New section', () => _name(context)),
    if (section.custom) (LucideIcons.pencil, 'Rename', () => _name(context, section: section)),
  ], last: section.custom ? ('Delete section', () => _delete(context, section)) : null);
}

/// What can be done with a channel or a direct message in a list.
Future<void> showChannelMenu(BuildContext context, ChannelRow row) {
  context = lasting(context);
  final place = rust.channelPlace(channelId: row.id);
  void move(bool up) => rust.moveChannel(sectionId: place.sectionId, channelId: row.id, up: up);
  return showActions(
    context,
    row.name,
    [
      if (row.unread || row.mentions > 0)
        (LucideIcons.checkCheck, 'Mark as read', () => rust.markRead(channelIds: [row.id])),
      (
        row.favorite ? LucideIcons.starOff : LucideIcons.star,
        row.favorite ? 'Remove from Favorites' : 'Add to Favorites',
        () => rust.favoriteChannel(channelId: row.id, favorite: !row.favorite),
      ),
      (
        row.muted ? LucideIcons.bell : LucideIcons.bellOff,
        row.muted ? 'Unmute' : 'Mute',
        () =>
            row.muted ? rust.muteChannel(channelId: row.id, mute: false) : chooseMute(context, row),
      ),
      (
        LucideIcons.info,
        'Details',
        () => Navigator.push(context, MaterialPageRoute<void>(builder: (_) => ChannelDetails(row))),
      ),
      if (row.kind case .public || .private)
        (LucideIcons.link, 'Copy link', () => copyChannelLink(context, row)),
      (LucideIcons.folderInput, 'Move to section', () => _moveTo(context, row, place)),
      if (place.canMoveUp) (LucideIcons.arrowUp, 'Move up', () => move(true)),
      if (place.canMoveDown) (LucideIcons.arrowDown, 'Move down', () => move(false)),
      (LucideIcons.pencil, 'Rename for me', () => openOwnName(context, row)),
      (LucideIcons.tag, 'Color tag', () => _tag(context, row)),
      if (row.hidden && row.kind != .direct && row.kind != .group)
        (LucideIcons.eye, 'Show on Home', () => choices.hideChannel(channelId: row.id))
      else if (row.kind case .public || .private)
        (LucideIcons.eyeOff, 'Hide from Home', () => _hide(context, row)),
      if (row.kind case .direct || .group)
        (
          LucideIcons.x,
          'Close conversation',
          () {
            rust.closeConversation(channelId: row.id);
            Core.read(context).pane?.leave(row);
          },
        ),
    ],
    last: row.canLeave ? ('Leave channel', () => leaveChannel(context, row)) : null,
    lastIcon: LucideIcons.logOut,
  );
}

/// Asks for the color of a channel's dot, which only the user sees.
Future<void> _tag(BuildContext context, ChannelRow row) async {
  final tags = choices.colorTags();
  final name = await pickOne(
    context,
    title: 'Color tag',
    choices: [('', 'No color'), for (final tag in tags) (tag.name, tag.label)],
    chosen: row.tag?.name ?? '',
    // Its name is beside it.
    leading: (name) => ExcludeSemantics(
      child: TagDot(tags.where((tag) => tag.name == name).firstOrNull, size: 16),
    ),
  );
  if (name != null) choices.tagChannel(channelId: row.id, tag: name);
}

/// Asks for how long a channel stays off Home.
Future<void> _hide(BuildContext context, ChannelRow row) async {
  final until = await pickOne(
    context,
    title: 'Hide ${row.name}',
    choices: const [
      (choices.HideUntil.mention, 'Until I am mentioned'),
      (choices.HideUntil.news, 'Until something new'),
    ],
  );
  if (until != null) choices.hideChannel(channelId: row.id, until: until);
}

/// Asks for how long to mute a channel. Muted, only mentions show as unread.
Future<void> chooseMute(BuildContext context, ChannelRow row) async {
  final now = DateTime.now();
  final choice = await pickOne<(bool, DateTime?)>(
    context,
    title: 'Mute ${row.name}',
    choices: [
      if (row.muted) ((false, null), 'Unmute'),
      ((true, now.add(const Duration(hours: 1))), 'For 1 hour'),
      ((true, now.add(const Duration(hours: 8))), 'For 8 hours'),
      ((true, DateTime(now.year, now.month, now.day + 1, 9)), 'Until tomorrow'),
      ((true, null), 'Until I unmute it'),
    ],
  );
  if (choice case (final mute, final until)?) {
    unawaited(
      rust.muteChannel(channelId: row.id, mute: mute, until: until?.millisecondsSinceEpoch),
    );
  }
}

Future<void> _sort(BuildContext context, ChannelSection section) async {
  final sort = await pickOne(
    context,
    title: 'Sort ${section.title}',
    choices: const [
      (rust.SectionSort.alphabetical, 'Alphabetically'),
      (rust.SectionSort.recent, 'By recent activity'),
      (rust.SectionSort.byHand, 'By hand'),
    ],
    chosen: section.sort,
  );
  if (sort != null) unawaited(rust.sortSection(sectionId: section.id, sort: sort));
}

Future<void> _moveTo(BuildContext context, ChannelRow row, rust.ChannelPlace place) async {
  const another = '';
  final id = await pickOne(
    context,
    title: 'Move ${row.name} to',
    choices: [
      for (final section in place.others) (section.id, section.title),
      (another, 'New section'),
    ],
  );
  if (id == null || !context.mounted) return;
  if (id == another) {
    _name(context, channel: row);
  } else {
    unawaited(rust.moveToSection(channelId: row.id, sectionId: id));
  }
}

Future<void> _delete(BuildContext context, ChannelSection section) async {
  final sure = await confirm(
    context,
    title: 'Delete ${section.title}?',
    text: 'Its channels go back to Channels and Direct Messages. You stay in every channel.',
    action: 'Delete',
  );
  if (sure) unawaited(rust.deleteSection(sectionId: section.id));
}

void _name(BuildContext context, {ChannelSection? section, ChannelRow? channel}) => Navigator.push(
  context,
  MaterialPageRoute<void>(
    builder: (_) => SectionNameScreen(section: section, channel: channel),
  ),
);

/// Names a new section, which starts with [channel] in it, or renames
/// [section].
class const SectionNameScreen({super.key, final ChannelSection? section, final ChannelRow? channel})
    extends StatefulWidget {
  @override
  State<SectionNameScreen> createState() => _SectionNameScreenState();
}

class _SectionNameScreenState extends State<SectionNameScreen> {
  static final _longest = rust.longestSectionName();
  late final _name = TextEditingController(text: widget.section?.title);

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  bool get _tooLong => _name.text.trim().characters.length > _longest;
  bool get _ready => _name.text.trim().isNotEmpty && !_tooLong;

  void _save() {
    if (!_ready) return;
    unawaited(switch (widget.section) {
      final section? => rust.renameSection(sectionId: section.id, name: _name.text),
      null => rust.createSection(name: _name.text, channelId: widget.channel?.id),
    });
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _name,
    builder: (context, _) => Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.section == null ? 'New section' : 'Rename section'),
        bottom: const BarLine(),
        actions: [
          BarButton(widget.section == null ? 'Create' : 'Save', onPressed: _ready ? _save : null),
        ],
      ),
      body: ListView(
        padding: pagePadding(context),
        children: [
          LabeledField(
            label: 'Name',
            controller: _name,
            autofocus: true,
            words: true,
            action: .done,
            problem: _tooLong ? 'Use at most $_longest characters.' : null,
            note: switch (widget.channel) {
              final channel? => '${channel.name} moves into it.',
              null => null,
            },
            onSubmitted: _save,
          ),
        ],
      ),
    ),
  );
}
