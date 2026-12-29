import 'dart:async';

import 'package:flutter/services.dart' show Clipboard, ClipboardData;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'banner.dart';
import 'bookmarks.dart';
import 'channel_notify.dart';
import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'emoji.dart';
import 'form.dart';
import 'lists.dart';
import 'message.dart';
import 'notes.dart';
import 'own_links.dart';
import 'parts.dart';
import 'sections.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/choices.dart' as choices;
import 'src/rust/api/rows.dart';
import 'src/rust/api/search.dart';

/// Opens the list of the team's channels, once they are there or it takes too long.
Future<void> openBrowse(BuildContext context) async {
  final core = Core.read(context);
  await openList(
    context,
    load: () {
      core.directory = null;
      rust.browseChannels();
    },
    ready: () => core.directory != null,
    builder: (_) => const BrowseScreen(),
  );
}

enum _Browsed { all, notJoined, archived }

/// The team's channels, to join or open. [openBrowse] opens it.
class const BrowseScreen({super.key}) extends StatefulWidget {
  @override
  State<BrowseScreen> createState() => _BrowseScreenState();
}

class _BrowseScreenState extends State<BrowseScreen> with Waits {
  late final StreamSubscription<ChannelRow> _opened;
  String _filter = '';
  _Browsed _shown = .all;

  /// The channel being joined.
  String? _joining;

  @override
  void initState() {
    super.initState();
    _opened = Core.read(context).opened.stream.listen((channel) {
      if (!mounted || channel.id != _joining) return;
      setState(() => _joining = null);
      rust.browseChannels();
      openConversation(context, channel);
    });
  }

  @override
  void dispose() {
    _opened.cancel();
    super.dispose();
  }

  void _tap(OpenChannel row) {
    if (row.joined || row.channel.archived) {
      openConversation(context, row.channel);
      return;
    }
    rust.joinChannel(channelId: row.channel.id);
    setState(() {
      _joining = row.channel.id;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final all = core.directory;
    final rows = _byMatch(
      all?.where(
            (row) => switch (_shown) {
              .all => !row.channel.archived,
              .notJoined => !row.channel.archived && !row.joined,
              .archived => row.channel.archived,
            },
          ) ??
          const <OpenChannel>[],
      // One that only its purpose names comes last.
      (row) =>
          row.channel.match(_filter) ??
          (row.channel.purpose.toLowerCase().contains(_filter) ? 4 : null),
    );
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Browse channels'),
        actions: [
          if (core.rights.createPublic || core.rights.createPrivate)
            BarButton(
              'Create',
              onPressed: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => const CreateChannelScreen()),
              ),
            ),
        ],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search channels',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Padding(
            padding: const .fromLTRB(16, 0, 16, 8),
            child: ChoiceBar<_Browsed>(
              _shown,
              choices: const {.all: 'All', .notJoined: 'Not joined', .archived: 'Archived'},
              onChanged: (shown) => setState(() => _shown = shown),
            ),
          ),
          const Divider(),
          Expanded(
            child: switch (rows) {
              _ when all == null => waiting(),
              [] => EmptyNote(
                _filter.isNotEmpty
                    ? 'No channel has that name.'
                    : switch (_shown) {
                        .all => 'This team has no channels.',
                        .notJoined => 'You are in every channel here.',
                        .archived => 'No archived channels.',
                      },
              ),
              _ => ListView.builder(
                keyboardDismissBehavior: .onDrag,
                padding: rowsPadding(context),
                itemCount: rows.length,
                itemBuilder: (context, index) => _OpenChannelTile(
                  rows[index],
                  joining: !failed && _joining == rows[index].channel.id,
                  onTap: () => _tap(rows[index]),
                ),
              ),
            },
          ),
        ],
      ),
    );
  }
}

class const _OpenChannelTile(
  final OpenChannel row, {
  required final bool joining,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final OpenChannel(:channel, :joined) = row;
    final about = [
      if (channel.members > 0) _people(channel.members),
      if (channel.purpose.isNotEmpty) channel.purpose,
    ].join(' · ');
    return MergeSemantics(
      child: Semantics(
        button: true,
        value: channel.kind == .private ? 'Private' : null,
        child: InkWell(
          onTap: joining ? null : onTap,
          child: Container(
            constraints: const BoxConstraints(minHeight: 60),
            padding: const .symmetric(horizontal: 16, vertical: 8),
            child: Row(
              spacing: 12,
              children: [
                Lead(
                  Icon(
                    channel.kind == .private ? LucideIcons.lock : LucideIcons.hash,
                    size: 20,
                    color: colors.onSurfaceVariant,
                  ),
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(channel.name, overflow: .ellipsis, style: text.bodyLarge),
                      if (about.isNotEmpty)
                        Text(
                          about,
                          maxLines: 2,
                          overflow: .ellipsis,
                          style: text.bodyMedium!.copyWith(color: colors.onSurfaceVariant),
                        ),
                    ],
                  ),
                ),
                if (joining)
                  const SizedBox.square(
                    dimension: 20,
                    child: CircularProgressIndicator.adaptive(strokeWidth: 2),
                  )
                else if (!channel.archived)
                  Text(
                    joined ? 'Joined' : 'Join',
                    style: text.labelLarge!.copyWith(
                      color: joined ? colors.onSurfaceVariant : colors.primary,
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

String _people(int count) => count == 1 ? '1 member' : '$count members';

/// Makes a new channel.
class const CreateChannelScreen({super.key}) extends StatefulWidget {
  @override
  State<CreateChannelScreen> createState() => _CreateChannelScreenState();
}

class _CreateChannelScreenState extends State<CreateChannelScreen> with ForAccount {
  final _name = TextEditingController();
  final _purpose = TextEditingController();
  late final StreamSubscription<ChannelRow> _opened;
  late final StreamSubscription<String> _failures;
  late final _rights = Core.read(context).rights;
  late bool _private = !_rights.createPublic;
  bool _creating = false;

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _opened = core.opened.stream.listen((channel) {
      if (mounted && _creating) openConversation(context, channel, replace: true);
    });
    _failures = core.failures.stream.listen((_) => setState(() => _creating = false));
  }

  @override
  void dispose() {
    _opened.cancel();
    _failures.cancel();
    _name.dispose();
    _purpose.dispose();
    super.dispose();
  }

  Future<void> _create() async {
    if (_creating || _name.text.trim().isEmpty) return;
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    if (!mayGo('Create it again.')) return;
    rust.createChannel(
      account: account,
      name: _name.text,
      purpose: _purpose.text,
      private: _private,
    );
    setState(() => _creating = true);
    // The new channel takes this screen's place, and a refusal ends the wait.
    await Core.read(context).answered(() => !mounted || !_creating, const Duration(seconds: 30));
    if (mounted && _creating) setState(() => _creating = false);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Create channel'),
      bottom: const BarLine(),
      actions: [
        ListenableBuilder(
          listenable: _name,
          builder: (context, _) => BarButton(
            'Create',
            onPressed: _creating || _name.text.trim().isEmpty ? null : _create,
          ),
        ),
      ],
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: rowsPadding(context, top: 16),
      children: [
        Padding(
          padding: const .symmetric(horizontal: 16),
          child: Column(
            spacing: 16,
            children: [
              LabeledField(
                label: 'Name',
                controller: _name,
                words: true,
                action: .next,
                autofocus: true,
              ),
              LabeledField(label: 'Purpose (optional)', controller: _purpose, action: .done),
            ],
          ),
        ),
        const SizedBox(height: 8),
        SwitchRow(
          'Private channel',
          about: _private
              ? 'Only people who are invited can join.'
              : 'Off, so anyone in the team can join.',
          value: _private,
          // Someone who may make only one kind sees which.
          onChanged: _rights.createPublic && _rights.createPrivate
              ? (value) => setState(() => _private = value)
              : null,
        ),
      ],
    ),
  );
}

/// Closes every screen about [channel], once the user is no longer in it.
void _close(BuildContext context, ChannelRow channel) {
  Core.read(context).pane?.leave(channel);
  Navigator.popUntil(context, (route) => route.isFirst);
}

/// Leaves a channel, once the user is sure.
Future<void> leaveChannel(BuildContext context, ChannelRow channel) async {
  final sure = await confirm(
    context,
    title: 'Leave ${channel.realName}?',
    text: channel.kind == .private
        ? 'Someone in it has to add you before you can come back.'
        : 'You can join again whenever you like.',
    action: 'Leave',
  );
  if (!sure || !context.mounted) return;
  unawaited(rust.leaveChannel(channelId: channel.id));
  _close(context, channel);
}

/// Copies the address of a channel.
void copyChannelLink(BuildContext context, ChannelRow channel) {
  Clipboard.setData(ClipboardData(text: rust.linkToChannel(channelId: channel.id)));
  say(context, 'Link copied');
}

/// Finds people to add to a channel.
Future<void> openAddPeople(BuildContext context, ChannelRow channel) {
  final core = Core.read(context);
  return openList(
    context,
    load: () {
      core.addable.remove(channel.id);
      rust.findAddable(channelId: channel.id);
    },
    ready: () => core.addable.containsKey(channel.id),
    builder: (_) => AddPeopleScreen(channel),
  );
}

/// What a channel is for and who is in it.
/// Opens a channel's details from a list, where no conversation has asked for
/// what they show: its header, what the user may do in it and so on.
Future<void> openDetails(BuildContext context, ChannelRow channel) {
  final core = Core.read(context);
  return openList(
    context,
    load: () {
      if (!core.screens.containsKey(channel.id)) rust.watchChannel(channelId: channel.id);
    },
    ready: () => core.about.containsKey(channel.id),
    builder: (_) => _Watched(channel, child: ChannelDetails(channel)),
  );
}

/// Stops what [openDetails] started, unless a conversation shows the channel
/// by now.
class const _Watched(final ChannelRow channel, {required final Widget child})
    extends StatefulWidget {
  @override
  State<_Watched> createState() => _WatchedState();
}

class _WatchedState extends State<_Watched> {
  late final MattyCore _core;

  @override
  void initState() {
    super.initState();
    _core = Core.read(context);
  }

  @override
  void dispose() {
    final id = widget.channel.id;
    if (!_core.screens.containsKey(id)) {
      _core.channels.remove(id);
      rust.closeChannel(channelId: id);
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => widget.child;
}

class const ChannelDetails(final ChannelRow channel, {super.key}) extends StatelessWidget {
  Future<void> _archive(BuildContext context) async {
    final sure = await confirm(
      context,
      title: 'Archive ${channel.realName}?',
      text:
          "Nobody can post in it any more and it leaves everyone's list. "
          'Its messages and files stay on the server.',
      action: 'Archive',
    );
    if (!sure || !context.mounted) return;
    unawaited(rust.archiveChannel(channelId: channel.id));
    _close(context, channel);
  }

  Future<void> _convert(BuildContext context, ChannelRow channel) async {
    final toPublic = channel.kind == .private;
    final sure = await confirm(
      context,
      title: 'Make ${channel.realName} ${toPublic ? 'public' : 'private'}?',
      text: toPublic
          ? 'Anyone on the team can find it in Browse channels and join without an invitation. '
                'Its history and members stay.'
          : 'Only its members will see it, and people join by invitation. '
                'Its history and members stay.',
      action: toPublic ? 'Make public' : 'Make private',
    );
    if (sure) unawaited(rust.convertChannel(channelId: channel.id, private: !toPublic));
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final row = core.latest(channel);
    final about = core.about[row.id];
    final archived = about?.archived ?? row.archived;
    final person = switch (row.userId) {
      final userId? => rust.people(userIds: [userId]).firstOrNull,
      null => null,
    };
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Details'),
        bottom: const BarLine(),
        actions: [
          if (about?.canEdit ?? false)
            BarButton(
              'Edit',
              onPressed: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => EditChannelScreen(row)),
              ),
            ),
        ],
      ),
      body: ListView(
        padding: rowsPadding(context, top: 16),
        children: [
          if (person != null) PersonHead(person) else _ChannelHead(row, archived: archived),
          if (about != null && about.header.isNotEmpty)
            Copied(
              'Header',
              about.header,
              child: Padding(
                padding: const .fromLTRB(16, 12, 16, 0),
                child: Blocks(about.headerBlocks),
              ),
            ),
          ActionBoxes([
            if (!archived) ...[
              (
                icon: LucideIcons.star,
                label: row.favorite ? 'Favorited' : 'Favorite',
                on: row.favorite,
                onTap: () => rust.favoriteChannel(channelId: row.id, favorite: !row.favorite),
              ),
              (
                icon: row.muted ? LucideIcons.bellOff : LucideIcons.bell,
                label: row.muted ? 'Muted' : 'Mute',
                on: row.muted,
                onTap: () => row.muted
                    ? rust.muteChannel(channelId: row.id, mute: false)
                    : chooseMute(context, row),
              ),
            ],
            // A group message has no name to search in.
            if (row.kind != .group)
              (
                icon: LucideIcons.search,
                label: 'Search',
                on: false,
                onTap: () => Navigator.push(
                  context,
                  MaterialPageRoute<void>(
                    builder: (_) => SearchScreen(searchInChannel(channelId: row.id), run: false),
                  ),
                ),
              ),
            if (row.kind == .group)
              (
                icon: LucideIcons.userPlus,
                label: 'Add people',
                on: false,
                onTap: () => _addToGroup(context, row),
              ),
            if (!archived && (row.kind == .public || row.kind == .private))
              (about?.canAdd ?? false)
                  ? (
                      icon: LucideIcons.userPlus,
                      label: 'Add people',
                      on: false,
                      onTap: () => openAddPeople(context, row),
                    )
                  : (
                      icon: LucideIcons.link,
                      label: 'Copy link',
                      on: false,
                      onTap: () => copyChannelLink(context, row),
                    ),
          ]),
          if (row.kind != .direct)
            _More(
              icon: LucideIcons.users,
              title: 'Members',
              count: row.members,
              onTap: () => _openMembers(context, row),
            ),
          if (!archived)
            _More(
              icon: LucideIcons.bell,
              title: 'Notifications',
              about: switch (row.mutedUntil) {
                final until? when row.muted => 'Muted until ${Moment(until).until(context)}',
                null when row.muted => 'Muted',
                _ => switch (about?.notify) {
                  final notify? => notifyName(notify.level ?? notify.usual),
                  null => notifyName(.mentions),
                },
              },
              onTap: () => openChannelNotify(context, row),
            ),
          _More(
            icon: LucideIcons.pin,
            title: 'Pinned messages',
            count: about?.pinned ?? 0,
            onTap: () => openPinned(context, row),
          ),
          _More(
            icon: LucideIcons.paperclip,
            title: 'Files',
            onTap: () => openChannelFiles(context, row),
          ),
          if (about?.bookmarks case final bookmarks?
              when bookmarks.canAdd || bookmarks.rows.isNotEmpty)
            _More(
              icon: LucideIcons.bookmark,
              title: 'Bookmarks',
              count: bookmarks.rows.length,
              onTap: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => BookmarksScreen(row.id)),
              ),
            ),
          const Divider(),
          _More(
            icon: LucideIcons.calendar,
            title: 'Jump to date',
            onTap: () => _jumpToDate(context, row),
          ),
          if (row.kind != .direct)
            _More(
              icon: LucideIcons.stickyNote,
              title: 'Private note',
              about: switch (choices.noteOn(what: .channel, id: row.id)) {
                '' => 'Only you see it',
                final note => note,
              },
              onTap: () =>
                  openNote(context, .channel, row.id, hint: 'Who to ask, where to find things'),
            ),
          _More(
            icon: LucideIcons.bookmarkPlus,
            title: 'My links',
            count: choices.channelLinks(channelId: row.id).length,
            onTap: () => openOwnLinks(context, row.id),
          ),
          if (!archived && (about?.canAdd ?? false) && row.kind != .group)
            SheetAction(LucideIcons.link, 'Copy link', onTap: () => copyChannelLink(context, row)),
          if (about?.bannerSettings case final banner?)
            _More(
              icon: LucideIcons.flag,
              title: 'Channel banner',
              about: banner.enabled ? 'On' : 'Off',
              onTap: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => EditBannerScreen(row.id, banner)),
              ),
            ),
          if (about?.canConvert ?? false)
            _More(
              icon: row.kind == .private ? LucideIcons.hash : LucideIcons.lock,
              title: row.kind == .private
                  ? 'Convert to public channel'
                  : 'Convert to private channel',
              onTap: () => _convert(context, row),
            ),
          if (row.kind == .group)
            _More(
              icon: LucideIcons.lock,
              title: 'Convert to private channel',
              onTap: () => _convertGroup(context, row),
            ),
          // Only over something: nobody leaves or archives a team's first channel.
          if (row.kind == .direct ||
              row.kind == .group ||
              (row.canLeave && !archived) ||
              (about?.canArchive ?? false) ||
              (about?.canUnarchive ?? false))
            const Divider(),
          if (row.kind case .direct || .group)
            SheetAction(
              LucideIcons.x,
              'Close conversation',
              onTap: () {
                rust.closeConversation(channelId: row.id);
                _close(context, row);
              },
            ),
          if (row.canLeave && !archived)
            SheetAction(
              LucideIcons.logOut,
              'Leave channel',
              danger: true,
              onTap: () => leaveChannel(context, row),
            ),
          if (about?.canArchive ?? false)
            SheetAction(
              LucideIcons.archive,
              'Archive channel',
              danger: true,
              onTap: () => _archive(context),
            ),
          if (about?.canUnarchive ?? false)
            SheetAction(
              LucideIcons.archiveRestore,
              'Unarchive channel',
              onTap: () => rust.unarchiveChannel(channelId: row.id),
            ),
        ],
      ),
    );
  }
}

/// What a channel is, in words.
String channelKind(ChannelRow row, {bool archived = false}) => switch (row.kind) {
  _ when archived => 'Archived channel',
  .public => 'Public channel',
  .private => 'Private channel',
  .group => 'Group message',
  .direct => 'Direct message',
};

/// A channel's name and what it is for, at the top of its details.
class const _ChannelHead(final ChannelRow row, {required final bool archived})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    final quiet = text.bodyMedium!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    final about = Core.of(context).about[row.id];
    final made = row.kind == .public || row.kind == .private ? about?.madeAt ?? 0 : 0;
    return Padding(
      padding: const .symmetric(horizontal: 16),
      child: Column(
        crossAxisAlignment: .start,
        spacing: 4,
        children: [
          Text(row.realName, style: text.titleLarge),
          Text(channelKind(row, archived: archived), style: quiet),
          if (about?.shared ?? false) Text('Shared with other servers', style: quiet),
          if (made > 0)
            Text(
              'Created ${about!.madeBy.isEmpty ? '' : 'by ${about.madeBy} '}'
              'on ${Moment(made).date(context)}',
              style: quiet,
            ),
          if (row.name != row.realName) Text('You call it ${row.name}', style: quiet),
          if (row.purpose.isNotEmpty)
            Copied(
              'Purpose',
              row.purpose,
              child: Padding(
                padding: const .only(top: 4),
                child: Text(row.purpose, style: text.bodyLarge),
              ),
            ),
        ],
      ),
    );
  }
}

/// Who someone is: their picture and names, what they do, and whether they are
/// here.
class const PersonHead(final PersonRow person, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final PersonRow(:id, :name, :username, :fullName, :position, :presence, :clock) = person;
    final text = TextTheme.of(context);
    final quiet = text.bodyMedium!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    final theirs = clock == null
        ? null
        : TimeOfDay.fromDateTime(DateTime.timestamp().add(Duration(seconds: clock)));
    final elsewhere = clock != null && clock != DateTime.now().timeZoneOffset.inSeconds;
    return Padding(
      padding: const .symmetric(horizontal: 16),
      child: Column(
        spacing: 4,
        children: [
          Padding(
            padding: const .only(bottom: 8),
            child: PresenceAvatar(userId: id, name: name, presence: presence, size: 96),
          ),
          Text(name, textAlign: .center, style: text.titleLarge),
          if (PersonTags.has(person))
            Padding(padding: const .symmetric(vertical: 4), child: PersonTags(person)),
          Text(
            [if (fullName.isNotEmpty) fullName, '@$username'].join(' · '),
            textAlign: .center,
            style: quiet,
          ),
          if (position.isNotEmpty) Text(position, textAlign: .center, style: text.bodyMedium),
          if (notEnded(person.status) case final status?)
            Row(
              mainAxisSize: .min,
              spacing: 8,
              children: [
                EmojiGlyph(name: status.name, emoji: status.emoji, size: 16),
                if (status.text.isNotEmpty) Flexible(child: Text(status.text)),
              ],
            ),
          Text(
            [
              if (!person.bot) ?presenceWord(presence),
              if (theirs != null && elsewhere)
                '${MaterialLocalizations.of(context).formatTimeOfDay(theirs, alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context))} for them',
            ].join(' · '),
            textAlign: .center,
            style: quiet,
          ),
        ],
      ),
    );
  }
}

/// A row of a channel's details that leads somewhere.
class const _More({
  required final IconData icon,
  required final String title,
  required final VoidCallback onTap,
  final String? about,
  final int count = 0,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    return ListTile(
      minTileHeight: about == null ? 52 : 60,
      leading: Icon(icon, size: 20),
      title: Text(title, style: text.bodyLarge),
      subtitle: about == null ? null : Text(about!),
      trailing: Row(
        mainAxisSize: .min,
        spacing: 8,
        children: [
          if (count > 0)
            Text('$count', style: text.bodyMedium!.copyWith(color: colors.onSurfaceVariant)),
          Icon(LucideIcons.chevronRight, size: 16, color: colors.onSurfaceVariant),
        ],
      ),
      onTap: onTap,
    );
  }
}

/// Changes a channel's name, what it is for and its header.
class const EditChannelScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<EditChannelScreen> createState() => _EditChannelScreenState();
}

class _EditChannelScreenState extends State<EditChannelScreen> with ForAccount {
  late final _name = TextEditingController(text: widget.channel.realName);
  late final _purpose = TextEditingController(text: widget.channel.purpose);
  late final _header = TextEditingController(
    text: Core.read(context).about[widget.channel.id]?.header,
  );
  bool _saving = false;

  bool _isSaved(MattyCore core) {
    final row = core.latest(widget.channel);
    return row.realName == _name.text.trim() &&
        row.purpose == _purpose.text.trim() &&
        (core.about[row.id]?.header ?? '') == _header.text.trim();
  }

  @override
  void dispose() {
    _name.dispose();
    _purpose.dispose();
    _header.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final core = Core.read(context);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    if (!_isSaved(core)) {
      if (!mayGo('Change it again.')) return;
      rust.changeChannel(
        account: account,
        channelId: widget.channel.id,
        name: _name.text,
        purpose: _purpose.text,
        header: _header.text,
      );
      setState(() => _saving = true);
      await core.answered(() => !mounted || _isSaved(core), const Duration(seconds: 30));
      if (!mounted) return;
      if (!_isSaved(core)) return setState(() => _saving = false);
    }
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Edit channel'),
      bottom: const BarLine(),
      actions: [
        ListenableBuilder(
          listenable: _name,
          builder: (context, _) =>
              BarButton('Save', onPressed: _saving || _name.text.trim().isEmpty ? null : _save),
        ),
      ],
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: pagePadding(context),
      children: [
        LabeledField(label: 'Name', controller: _name, words: true, action: .next),
        const SizedBox(height: 16),
        LabeledField(label: 'Purpose (optional)', controller: _purpose, action: .next),
        const SizedBox(height: 16),
        LabeledField(label: 'Header (optional)', controller: _header, long: true),
      ],
    ),
  );
}

/// Opens a channel at its first message on a day, or on one of the six after it.
Future<void> _jumpToDate(BuildContext context, ChannelRow channel) async {
  final core = Core.read(context);
  final workspace = core.workspace;
  final now = DateTime.now();
  final today = DateTime(now.year, now.month, now.day);
  final start = await pickOne(
    context,
    title: 'Jump to date',
    choices: const [
      (-7, 'A week ago'),
      (-30, 'A month ago'),
      (0, 'Another day'),
      (1, 'The first message'),
    ],
    chosen: null,
  );
  if (start == null || !context.mounted) return;
  final day = switch (start) {
    1 => null,
    0 => await pickDay(context, title: 'Jump to date', from: DateTime(2010), to: today),
    _ => DateTime(today.year, today.month, today.day + start),
  };
  if (day == null && start != 1 || core.workspace != workspace) return;
  final days = [
    if (day != null)
      for (var after = 0; after < 7; after++) DateTime(day.year, day.month, day.day + after),
  ].where((day) => !day.isAfter(today));
  final found = await core.answer(
    core.datesFound.stream.where((found) => found.channelId == channel.id),
    () => rust.jumpToDate(
      channelId: channel.id,
      days: [for (final day in days) (dayCode(day), day.millisecondsSinceEpoch)],
      offset: now.timeZoneOffset.inSeconds,
    ),
  );
  if (found == null || !context.mounted) return;
  if (found.postId case final postId?) {
    await openConversation(context, channel, showing: postId);
  } else {
    core.failures.add(
      day == null
          ? 'This channel has no messages yet.'
          : 'No messages on that day or in the six days after it.',
    );
  }
}

/// Makes a private channel of a group message, once it is known which teams
/// everyone in it is in.
Future<void> _convertGroup(BuildContext context, ChannelRow group) async {
  final core = Core.read(context);
  final workspace = core.workspace;
  final found = await core.answer(
    core.commonTeams.stream.where((found) => found.channelId == group.id),
    () => rust.findCommonTeams(channelId: group.id),
  );
  if (found == null || !context.mounted || core.workspace != workspace) return;
  if (found.teams.isEmpty) {
    return core.failures.add(
      "No team has everyone here in it, so this conversation can't become a channel.",
    );
  }
  await Navigator.push(
    context,
    MaterialPageRoute<void>(builder: (_) => ConvertGroupScreen(group, found.teams)),
  );
}

/// Names the private channel a group message becomes, in one of [teams].
class const ConvertGroupScreen(
  final ChannelRow group,
  final List<(String, String)> teams, {
  super.key,
}) extends StatefulWidget {
  @override
  State<ConvertGroupScreen> createState() => _ConvertGroupScreenState();
}

class _ConvertGroupScreenState extends State<ConvertGroupScreen> with ForAccount {
  final _name = TextEditingController();
  late String _teamId = widget.teams
      .firstWhere((team) => team.$1 == Core.read(context).teamId, orElse: () => widget.teams.first)
      .$1;
  bool _converting = false;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _convert() async {
    if (_converting || _name.text.trim().isEmpty) return;
    if (!mayGo('Convert it again.')) return;
    final core = Core.read(context);
    final name = _name.text.trim();
    setState(() => _converting = true);
    final channel = await core.answer(
      core.opened.stream.where((channel) => channel.id == widget.group.id),
      () => rust.convertGroup(
        account: account,
        channelId: widget.group.id,
        teamId: _teamId,
        name: name,
      ),
    );
    if (!mounted) return;
    if (channel == null) return setState(() => _converting = false);
    final navigator = Navigator.of(context)..popUntil((route) => route.isFirst);
    say(navigator.context, '$name is a private channel now');
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Convert to channel'),
      bottom: const BarLine(),
      actions: [
        ListenableBuilder(
          listenable: _name,
          builder: (context, _) => BarButton(
            'Convert',
            onPressed: _converting || _name.text.trim().isEmpty ? null : _convert,
          ),
        ),
      ],
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: pagePadding(context),
      children: [
        const Text(
          "Everyone here and the whole history move to a new private channel. It can't be turned "
          'back into a group message.',
        ),
        const SizedBox(height: 16),
        LabeledField(
          label: 'Channel name',
          controller: _name,
          words: true,
          autofocus: true,
          action: .done,
        ),
        if (widget.teams case [(_, final team)]) ...[
          const SizedBox(height: 16),
          Text('It moves to $team, the only team everyone here is in.'),
        ] else
          Padding(
            padding: const .only(top: 16),
            child: Labeled(
              label: 'Team',
              child: Column(
                children: [
                  for (final (id, team) in widget.teams)
                    ListTile(
                      contentPadding: .zero,
                      title: Text(team),
                      selected: id == _teamId,
                      selectedColor: ColorScheme.of(context).onSurface,
                      trailing: id == _teamId
                          ? Icon(
                              LucideIcons.check,
                              size: 20,
                              color: ColorScheme.of(context).primary,
                            )
                          : null,
                      onTap: () => setState(() => _teamId = id),
                    ),
                ],
              ),
            ),
          ),
      ],
    ),
  );
}

/// Changes the line at a channel's top.
class const EditBannerScreen(final String channelId, final BannerSettings saved, {super.key})
    extends StatefulWidget {
  @override
  State<EditBannerScreen> createState() => _EditBannerScreenState();
}

class _EditBannerScreenState extends State<EditBannerScreen> with ForAccount {
  static const _colors = [
    ('Gray', 0xdddddd),
    ('Red', 0xd24b4e),
    ('Orange', 0xec8832),
    ('Yellow', 0xffbc1f),
    ('Green', 0x3db887),
    ('Blue', 0x1c58d9),
  ];

  late final _text = TextEditingController(text: widget.saved.text);
  late bool _enabled = widget.saved.enabled;
  late int _color = widget.saved.color;
  bool _saving = false;

  bool _isSaved(MattyCore core) =>
      core.about[widget.channelId]?.bannerSettings ==
      BannerSettings(enabled: _enabled, text: _text.text.trim(), color: _color);

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final core = Core.read(context);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    if (!_isSaved(core)) {
      if (!mayGo('Change it again.')) return;
      rust.changeBanner(
        account: account,
        channelId: widget.channelId,
        banner: BannerSettings(enabled: _enabled, text: _text.text, color: _color),
      );
      setState(() => _saving = true);
      await core.answered(() => !mounted || _isSaved(core), const Duration(seconds: 30));
      if (!mounted) return;
      if (!_isSaved(core)) return setState(() => _saving = false);
    }
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _text,
    builder: (context, _) {
      final written = _text.text.trim();
      final colors = ColorScheme.of(context);
      return Screen(
        appBar: AppBar(
          titleSpacing: 0,
          title: const Text('Channel banner'),
          bottom: const BarLine(),
          actions: [
            BarButton(
              'Save',
              onPressed: _saving || (_enabled && written.isEmpty) || written.length > 1024
                  ? null
                  : _save,
            ),
          ],
        ),
        body: ListView(
          keyboardDismissBehavior: .onDrag,
          padding: rowsPadding(context),
          children: [
            Setting(
              title: 'Show a banner',
              about: 'A line at the top of the channel, for everyone in it.',
              value: _enabled,
              onChanged: (on) => setState(() => _enabled = on),
            ),
            Padding(
              padding: const .all(16),
              child: LabeledField(
                label: 'Text',
                controller: _text,
                long: true,
                problem: written.length > 1024 ? 'Use at most 1024 characters.' : null,
              ),
            ),
            Padding(
              padding: const .fromLTRB(16, 0, 16, 8),
              child: Text('Color', style: TextTheme.of(context).labelLarge),
            ),
            Padding(
              padding: const .symmetric(horizontal: 8),
              child: Wrap(
                children: [
                  for (final (name, color) in [
                    ..._colors,
                    // One picked on a computer.
                    if (!_colors.any((known) => known.$2 == widget.saved.color))
                      ('The color now', widget.saved.color),
                  ])
                    Semantics(
                      button: true,
                      selected: color == _color,
                      label: name,
                      child: InkResponse(
                        onTap: () => setState(() => _color = color),
                        child: Container(
                          width: 32,
                          height: 32,
                          margin: const .all(8),
                          foregroundDecoration: ShapeDecoration(
                            shape: CircleBorder(
                              side: color == _color
                                  ? BorderSide(color: colors.primary, width: 3)
                                  : BorderSide(color: colors.outlineVariant),
                            ),
                          ),
                          decoration: ShapeDecoration(
                            shape: const CircleBorder(),
                            color: Color(0xff000000 | color),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
            if (written.isNotEmpty)
              if (rust.bannerPreview(text: written, color: _color) case final note?) ...[
                Padding(
                  padding: const .fromLTRB(16, 16, 16, 8),
                  child: Text('Preview', style: TextTheme.of(context).labelLarge),
                ),
                BannerLine(note),
              ],
          ],
        ),
      );
    },
  );
}

/// A group message cannot get more people, so this starts another with those in
/// [group] and whoever the user adds.
Future<void> _addToGroup(BuildContext context, ChannelRow group) async {
  final core = Core.read(context);
  await openList(
    context,
    load: () => rust.loadMembers(channelId: group.id),
    ready: () => core.members.containsKey(group.id),
    builder: (_) => NewMessageScreen(
      chosen: {
        for (final person in core.members[group.id] ?? const <PersonRow>[])
          if (person.id != core.me?.id) person.id,
      },
    ),
  );
}

Future<void> _openMembers(BuildContext context, ChannelRow channel) async {
  final core = Core.read(context);
  await openList(
    context,
    load: () => rust.loadMembers(channelId: channel.id),
    ready: () => core.members.containsKey(channel.id),
    builder: (_) => MembersScreen(channel),
  );
}

/// Everyone in a channel.
class const MembersScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<MembersScreen> createState() => _MembersScreenState();
}

class _MembersScreenState extends State<MembersScreen> with Waits {
  String _filter = '';

  Future<void> _remove(PersonRow person) async {
    final channel = Core.read(context).latest(widget.channel);
    final sure = await confirm(
      context,
      title: 'Remove ${person.name}?',
      text: channel.kind == .private
          ? 'Someone in ${channel.name} has to add them before they can come back.'
          : 'They can join ${channel.name} again whenever they like.',
      action: 'Remove',
    );
    if (sure) unawaited(rust.removeMember(channelId: channel.id, userId: person.id));
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Members'),
      actions: [
        if (Core.of(context).about[widget.channel.id]?.canAdd ?? widget.channel.kind != .group)
          IconButton(
            tooltip: 'Add people',
            onPressed: () => openAddPeople(context, widget.channel),
            icon: const Icon(LucideIcons.userPlus, size: 24),
          ),
      ],
    ),
    body: PeopleList(
      Core.of(context).members[widget.channel.id],
      waiting: waiting,
      filter: _filter,
      onFilter: (text) => setState(() => _filter = text),
      row: (person) => PersonTile(
        person,
        onTap: () {
          final core = Core.read(context);
          final about = core.about[widget.channel.id];
          final me = person.id == core.me?.id;
          showPerson(
            context,
            person,
            onAdmin: !me && (about?.canSetAdmins ?? false)
                ? () => rust.setChannelAdmin(
                    channelId: widget.channel.id,
                    userId: person.id,
                    admin: !person.admin,
                  )
                : null,
            onRemove: !me && (about?.canRemove ?? false) ? () => _remove(person) : null,
          );
        },
      ),
    ),
  );
}

/// People of the team to add to a channel.
class const AddPeopleScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<AddPeopleScreen> createState() => _AddPeopleScreenState();
}

class _AddPeopleScreenState extends State<AddPeopleScreen> with Waits {
  final _chosen = <String>{};
  String _filter = '';
  bool _adding = false;

  Future<void> _add() async {
    final core = Core.read(context);
    final channel = widget.channel;
    final ids = _chosen.toList();
    final count = core.latest(channel).members + ids.length;
    // The list of a very large channel stops short, but the count does not.
    bool there() =>
        core.latest(channel).members >= count ||
        {...?core.members[channel.id]?.map((person) => person.id)}.containsAll(ids);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    unawaited(rust.addMembers(channelId: channel.id, userIds: ids));
    setState(() => _adding = true);
    await core.answered(() => !mounted || there(), const Duration(seconds: 30));
    if (!mounted) return;
    if (there()) return Navigator.pop(context);
    setState(() => _adding = false);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Add people'),
      actions: [
        BarButton(
          _chosen.isEmpty ? 'Add' : 'Add ${_chosen.length}',
          onPressed: _adding || _chosen.isEmpty ? null : _add,
        ),
      ],
    ),
    body: PeopleList(
      Core.of(context).addable[widget.channel.id],
      waiting: waiting,
      filter: _filter,
      nobody: 'Everyone in the team is in this channel.',
      onFilter: (text) => setState(() => _filter = text),
      row: (person) => PersonTile(
        person,
        chosen: _chosen.contains(person.id),
        onTap: () => setState(() {
          if (!_chosen.remove(person.id)) _chosen.add(person.id);
        }),
      ),
    ),
  );
}

/// People with a box to find one.
class const PeopleList(
  final List<PersonRow>? people, {
  super.key,
  required final Widget Function() waiting,
  required final String filter,
  required final ValueChanged<String> onFilter,
  required final Widget Function(PersonRow person) row,
  final String nobody = 'Nobody is in this channel.',
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = people?.named(filter) ?? const [];
    return Column(
      children: [
        SearchBox('Search people', onChanged: (text) => onFilter(text.toLowerCase())),
        Expanded(
          child: switch (rows) {
            _ when people == null => waiting(),
            [] => EmptyNote(filter.isEmpty ? nobody : 'Nobody has that name.'),
            _ => ListView.builder(
              keyboardDismissBehavior: .onDrag,
              padding: rowsPadding(context),
              itemCount: rows.length,
              itemBuilder: (context, index) => row(rows[index]),
            ),
          },
        ),
      ],
    );
  }
}

extension PersonSearch on Iterable<PersonRow> {
  /// Those that [filter] names, the best match first and otherwise in their
  /// order. [filter] is in lower case, and can be an @username.
  List<PersonRow> named(String filter) {
    final wanted = _withoutAt(filter);
    return _byMatch(this, (row) => _match(wanted, [row.name.toLowerCase(), row.username]));
  }
}

extension ChannelSearch on Iterable<ChannelRow> {
  /// The same for channels, and for the people direct messages are with.
  List<ChannelRow> named(String filter) =>
      filter.isEmpty ? toList() : _byMatch(this, (row) => row.match(filter));
}

extension ChannelMatch on ChannelRow {
  /// How well [filter] names it, 0 being best, or null when it does not.
  int? match(String filter) {
    final wanted = userId == null ? filter : _withoutAt(filter);
    final match = _match(wanted, [name.toLowerCase(), realName.toLowerCase()]);
    // A group's name has everyone in it, and the person alone comes first.
    return match != null && match > 0 && kind == .group ? match + 1 : match;
  }
}

String _withoutAt(String filter) => filter.replaceFirst(RegExp('^@+'), '');

final _wordEnd = RegExp(r'[^\p{L}\p{N}]+', unicode: true);

/// 0 for a whole name, 1 for its start, 2 for the start of a word in it and 3
/// for anywhere else.
int? _match(String wanted, List<String> names) {
  int? best;
  for (final name in names) {
    if (!name.contains(wanted)) continue;
    final match = name == wanted
        ? 0
        : name.startsWith(wanted)
        ? 1
        : name.split(_wordEnd).any((word) => word.startsWith(wanted))
        ? 2
        : 3;
    if (best == null || match < best) best = match;
  }
  return best;
}

List<T> _byMatch<T>(Iterable<T> rows, int? Function(T row) match) {
  final found = [
    for (final row in rows)
      if (match(row) case final match?) (row, match),
  ];
  return [
    for (var rank = 0; rank <= 4; rank++)
      for (final (row, match) in found)
        if (match == rank) row,
  ];
}

/// One person in a list. With [chosen] it can be ticked.
class const PersonTile(
  final PersonRow person, {
  super.key,
  final VoidCallback? onTap,
  final bool? chosen,

  /// More about them, at the end.
  final Widget? end,

  /// As large as a direct message, for a list that has those too.
  final bool large = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final PersonRow(:id, :name, :username, :presence, :admin) = person;
    final colors = ColorScheme.of(context);
    return Semantics(
      checked: chosen,
      value: presenceWord(presence),
      child: ListTile(
        minTileHeight: large ? 72 : 60,
        leading: PresenceAvatar(userId: id, name: name, presence: presence, size: 40),
        title: Row(
          spacing: 8,
          children: [
            Flexible(
              child: Text(name, overflow: .ellipsis, style: TextTheme.of(context).bodyLarge),
            ),
            if (person.bot || person.guest) PersonTags(person, brief: true),
          ],
        ),
        subtitle: Text('@$username'),
        trailing: switch (chosen) {
          null when admin => Text(
            'Admin',
            style: TextTheme.of(context).bodyMedium!.copyWith(color: colors.onSurfaceVariant),
          ),
          null => end,
          true => Icon(LucideIcons.circleCheck, size: 24, color: colors.primary),
          false => Icon(LucideIcons.circle, size: 24, color: colors.outline),
        },
        onTap: onTap,
      ),
    );
  }
}
