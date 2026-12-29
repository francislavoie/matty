import 'dart:async';

import 'package:cupertino_ui/cupertino_ui.dart' show CupertinoTabBar;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'activity.dart';
import 'banner.dart';
import 'conversation.dart';
import 'channels.dart';
import 'core.dart';
import 'dates.dart';
import 'emoji.dart';
import 'lists.dart';
import 'mfa.dart';
import 'message.dart' show emojiSized;
import 'parts.dart';
import 'sections.dart';
import 'src/rust/api/actions.dart' show catchUp, closeAnnouncement, loadPreview;
import 'src/rust/api/rows.dart';
import 'src/rust/api/sections.dart' as rust;
import 'split.dart';
import 'teams.dart';
import 'you.dart';

/// The four tabs. Each keeps its place while another is open.
class const Shell({super.key}) extends StatelessWidget {
  /// Under a screen that hides them, the tabs wait to hear of changes until
  /// they show again. A sheet or a screen on its way out leaves them in sight.
  @override
  Widget build(BuildContext context) => Core(
    core: Core.read(context),
    shown: TickerMode.valuesOf(context).enabled,
    child: const SideBySide(child: _Tabs()),
  );
}

class const _Tabs() extends StatefulWidget {
  static const _tabs = [ChannelsTab(), MessagesTab(), ActivityTab(), YouTab()];

  @override
  State<_Tabs> createState() => _TabsState();
}

class _TabsState extends State<_Tabs> {
  /// Each tab's list has its own place, and goes to its top by itself.
  final _lists = [for (final _ in _Tabs._tabs) ScrollController()];

  @override
  void dispose() {
    for (final list in _lists) {
      list.dispose();
    }
    super.dispose();
  }

  /// The tab that shows, and what is unread in each of them.
  static (int, int, int, bool, int) _waiting(MattyCore core) {
    // What waits in the channels of any team, and on the other servers.
    final others = core.accounts.all.where((account) => account != core.accounts.current);
    return (
      core.tab,
      core.messages.fold(0, (sum, row) => sum + row.mentions),
      core.teams.fold(0, (sum, team) => sum + team.mentions) +
          others.fold(0, (sum, server) => sum + core.mentionsOn(server)),
      core.teams.any((team) => team.unread) || others.any(core.isUnread),
      core.unreadMentions,
    );
  }

  /// Tapping the tab that shows takes it to its top.
  void _tap(int index) {
    final core = Core.read(context);
    if (index != core.tab) return core.showTab(index);
    for (final place in _lists[index].positions) {
      if (place.pixels <= 0) continue;
      if (MediaQuery.reduceMotionOf(context)) {
        place.jumpTo(0);
      } else {
        place.animateTo(0, duration: Durations.medium2, curve: Easing.standard);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final core = Core.read(context);
    final shown = TickerMode.valuesOf(context).enabled;
    final (tab, waiting, atHome, unread, mentions) = Core.watch(context, #tabs, _waiting);
    final shell = Scaffold(
      body: IndexedStack(
        index: tab,
        children: [
          // A tab out of sight is not drawn again, so a spinner left in one
          // would turn for ever.
          for (final (at, screen) in _Tabs._tabs.indexed)
            TickerMode(
              enabled: at == tab,
              child: Core(
                core: core,
                shown: shown && at == tab,
                child: PrimaryScrollController(controller: _lists[at], child: screen),
              ),
            ),
        ],
      ),
      bottomNavigationBar: Column(
        mainAxisSize: .min,
        children: [
          const OfflineNote(),
          // The bar has a fixed height, so its labels only grow a little.
          MediaQuery.withClampedTextScaling(
            maxScaleFactor: 1.3,
            child: CupertinoTabBar(
              currentIndex: tab,
              onTap: _tap,
              iconSize: 24,
              backgroundColor: colors.surface,
              activeColor: colors.primary,
              inactiveColor: colors.onSurfaceVariant,
              border: Border(top: BorderSide(color: colors.outlineVariant)),
              height: 54,
              items: [
                _tabItem('Home', LucideIcons.house, atHome, unread),
                _tabItem('Messages', LucideIcons.messageCircle, waiting),
                _tabItem('Activity', LucideIcons.bell, mentions),
                _tabItem('You', LucideIcons.userRound),
              ],
            ),
          ),
        ],
      ),
    );
    // Android's back goes Home before it leaves the app.
    return PopScope(
      canPop: tab == 0,
      onPopInvokedWithResult: (popped, _) {
        if (!popped) core.showTab(0);
      },
      child: OwnKeyboard(child: shell),
    );
  }
}

BottomNavigationBarItem _tabItem(
  String label,
  IconData icon, [
  int count = 0,
  bool unread = false,
]) => BottomNavigationBarItem(
  label: label,
  // Keeps the icon and its badge clear of the line above the bar.
  icon: Padding(
    padding: const .only(top: 4),
    child: Semantics(
      value: count > 0
          ? mentionWords(count)
          : unread
          ? 'Unread'
          : null,
      excludeSemantics: true,
      child: count > 0
          ? Badge.count(count: count, offset: const Offset(8, -2), child: Icon(icon))
          : Builder(
              builder: (context) => Badge(
                isLabelVisible: unread,
                smallSize: 8,
                backgroundColor: ColorScheme.of(context).primary,
                child: Icon(icon),
              ),
            ),
    ),
  ),
);

/// The team's channels under the user's own categories.
class const ChannelsTab({super.key}) extends StatefulWidget {
  @override
  State<ChannelsTab> createState() => _ChannelsTabState();
}

class _ChannelsTabState extends State<ChannelsTab> {
  /// Sections just closed or opened, until the server's copy says the same.
  final _tapped = <String, bool>{};
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    for (final section in Core.of(context).sections) {
      if (_tapped[section.id] == section.collapsed) _tapped.remove(section.id);
    }
  }

  bool _closed(ChannelSection section) => _tapped[section.id] ?? section.collapsed;

  void _toggle(ChannelSection section) {
    final closed = !_closed(section);
    setState(() => _tapped[section.id] = closed);
    rust.collapseSection(sectionId: section.id, collapsed: closed);
  }

  bool _hidden = false;

  /// The first channels are here. What is above them waits, or it would move
  /// as each part of it came.
  bool _ready = false;

  /// A closed category still shows what is unread, as in Mattermost.
  bool _shows(ChannelSection section, ChannelRow row) =>
      (_hidden || !row.away) && (!_closed(section) || row.unread || row.mentions > 0);

  Widget _tiles(List<ChannelRow> rows) => SliverList.builder(
    itemCount: rows.length,
    itemBuilder: (context, index) => ChannelTile.of(rows[index]),
  );

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final all = core.sections.expand((section) => section.channels);
    final away = all.where((row) => row.away).length;
    _ready |= core.sections.isNotEmpty || core.loaded && core.teams.isEmpty || core.needsMfa;
    return Screen(
      appBar: AppBar(title: const TeamTitle(), actions: const [_AddButton()]),
      body: !_ready
          ? const Center(child: CircularProgressIndicator.adaptive())
          : Column(
              children: [
                if (core.teams.length > 1) const SizedBox(width: .infinity, child: TeamBar()),
                if (core.me?.announcement case final told?) ...[
                  BannerLine(told, onClose: told.canClose ? closeAnnouncement : null),
                  const SizedBox(height: 8),
                ],
                Expanded(
                  child: RefreshIndicator.adaptive(
                    onRefresh: () async {
                      unawaited(catchUp());
                      // What was missed comes on its own, as it always does.
                      await Future<void>.delayed(const Duration(milliseconds: 800));
                    },
                    child: CustomScrollView(
                      // Each team keeps its place.
                      key: PageStorageKey(core.teamId),
                      physics: const AlwaysScrollableScrollPhysics(),
                      keyboardDismissBehavior: .onDrag,
                      slivers: [
                        const SliverToBoxAdapter(child: _SearchButton()),
                        if (core.needsMfa) const SliverToBoxAdapter(child: _MfaNeeded()),
                        if (core.teams.isNotEmpty)
                          SliverList.list(
                            children: [
                              if (core.me?.display.threads ?? true)
                                HomeRow(
                                  icon: LucideIcons.messageSquareText,
                                  label: 'Threads',
                                  note: core.unreadThreads > 0 ? '${core.unreadThreads} new' : null,
                                  strong: core.unreadThreads > 0,
                                  onTap: () => _push(context, const ThreadsScreen()),
                                ),
                              if (core.drafts.isNotEmpty || core.scheduled.isNotEmpty)
                                HomeRow(
                                  icon: LucideIcons.pencilLine,
                                  label: 'Drafts',
                                  note: core.drafts.isEmpty ? null : '${core.drafts.length}',
                                  onTap: () => _push(context, const DraftsScreen()),
                                ),
                              HomeRow(
                                icon: LucideIcons.bookmark,
                                label: 'Saved',
                                onTap: () => openSaved(context),
                              ),
                            ],
                          ),
                        if (core.teams.isEmpty && !core.needsMfa)
                          const SliverFillRemaining(hasScrollBody: false, child: NoTeams())
                        else if (core.sections.isEmpty && !core.needsMfa)
                          const SliverFillRemaining(
                            hasScrollBody: false,
                            child: Center(child: CircularProgressIndicator.adaptive()),
                          ),
                        for (final section in core.sections)
                          SliverMainAxisGroup(
                            key: ValueKey(section.id),
                            slivers: [
                              PinnedHeaderSliver(
                                child: SectionHeader(
                                  section.title,
                                  open: !_closed(section),
                                  muted: section.muted,
                                  onTap: section.kept ? () => _toggle(section) : null,
                                  onLongPress: () => showSectionMenu(context, section),
                                ),
                              ),
                              _tiles([...section.channels.where((row) => _shows(section, row))]),
                            ],
                          ),
                        if (away > 0)
                          SliverToBoxAdapter(
                            child: HomeRow(
                              icon: _hidden ? LucideIcons.eye : LucideIcons.eyeOff,
                              label: _hidden ? 'Hide $away again' : '$away hidden',
                              onTap: () => setState(() => _hidden = !_hidden),
                            ),
                          ),
                        const SliverPadding(padding: .only(bottom: 16)),
                      ],
                    ),
                  ),
                ),
              ],
            ),
    );
  }
}

void _push(BuildContext context, Widget screen) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));

/// Opens the search, and looks like the box there.
class const _SearchButton() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    button: true,
    label: 'Search',
    child: GestureDetector(
      onTap: () => _push(context, const SearchScreen('')),
      child: const AbsorbPointer(
        child: ExcludeFocus(child: ExcludeSemantics(child: SearchBox('Search'))),
      ),
    ),
  );
}

/// What can be started from Home, as in Mattermost.
class const _AddButton() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final MattyCore(:teams, :teamId, :rights) = Core.of(context);
    final team = teams.where((team) => team.id == teamId).firstOrNull;
    if (team == null) return const NewMessageButton();
    return IconButton(
      tooltip: 'Add',
      onPressed: () => showSheet(
        context,
        (_, close) => [
          for (final (icon, label, act) in [
            (LucideIcons.squarePen, 'New message', () => _push(context, const NewMessageScreen())),
            if (rights.browse) (LucideIcons.hash, 'Browse channels', () => openBrowse(context)),
            if (rights.createPublic || rights.createPrivate)
              (
                LucideIcons.plus,
                'Create channel',
                () => _push(context, const CreateChannelScreen()),
              ),
            if (rights.invite)
              (LucideIcons.userPlus, 'Invite people', () => openInvite(context, team)),
          ])
            SheetAction(icon, label, onTap: () => close(act)),
        ],
      ),
      icon: const Icon(LucideIcons.plus),
    );
  }
}

/// Starts a message to someone.
class const NewMessageButton({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => IconButton(
    tooltip: 'New message',
    onPressed: () => _push(context, const NewMessageScreen()),
    icon: const Icon(LucideIcons.squarePen, size: 24),
  );
}

/// One line of Home: a channel, or a list such as Drafts.
class const HomeRow({
  super.key,
  final IconData? icon,

  /// A picture in place of the icon.
  final Widget? picture,
  required final String label,
  required final VoidCallback onTap,
  final VoidCallback? onLongPress,
  final String? note,
  final bool strong = false,
  final Widget? badge,
  final ColorTag? tag,
  final StatusLine? status,

  /// What only its icon or its color shows, for a screen reader.
  final List<String> about = const [],
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final color = strong ? colors.onSurface : colors.onSurfaceVariant;
    final weight = strong ? FontWeight.w600 : FontWeight.w400;
    return Semantics(
      button: true,
      label: strong ? 'Unread' : null,
      value: about.join(', '),
      child: InkWell(
        onTap: onTap,
        onLongPress: onLongPress,
        child: Container(
          constraints: const BoxConstraints(minHeight: 44),
          padding: const .symmetric(horizontal: 16, vertical: 4),
          child: Row(
            spacing: 12,
            children: [
              Lead(picture ?? Icon(icon, size: 20, color: color)),
              Expanded(
                child: Tagged(
                  tag,
                  WithStatus(
                    status,
                    Text(
                      label,
                      overflow: .ellipsis,
                      style: text.bodyLarge!.copyWith(color: color, fontWeight: weight),
                    ),
                  ),
                ),
              ),
              if (note case final note?)
                Text(
                  note,
                  style: text.labelLarge!.copyWith(color: color, fontWeight: weight),
                ),
              ?badge,
            ],
          ),
        ),
      ),
    );
  }
}

/// The open team's name, or the server's when [TeamBar] names the teams. It
/// opens a menu with what can be done with the team, and the user's servers.
class const TeamTitle({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final colors = ColorScheme.of(context);
    final team = core.teams.where((team) => team.id == core.teamId).firstOrNull;
    if (team == null) return const SizedBox.shrink();
    final only = core.teams.length == 1;
    final servers = core.accounts.all.where((account) => account != core.accounts.current);
    final waiting = servers.fold(0, (sum, server) => sum + core.mentionsOn(server));
    final title = Row(
      mainAxisSize: .min,
      spacing: 8,
      children: [
        if (only) TeamTile(team.id, team.name, size: 32),
        Flexible(
          child: Text(
            only ? team.name : core.accounts.current?.name ?? 'Demo',
            overflow: .ellipsis,
            style: TextTheme.of(context).titleLarge,
          ),
        ),
        Icon(LucideIcons.chevronDown, size: 16, color: colors.onSurfaceVariant),
        Semantics(
          label: 'Other servers',
          child: UnreadMark(mentions: waiting, unread: servers.any(core.isUnread)),
        ),
      ],
    );
    return Semantics(
      button: true,
      child: InkWell(
        onTap: () => showTeamMenu(context),
        child: ConstrainedBox(constraints: const BoxConstraints(minHeight: 44), child: title),
      ),
    );
  }
}

/// A section's name, which opens and closes it.
class const SectionHeader(
  final String title, {
  super.key,
  required final bool open,

  /// Opens and closes it, unless it is always open.
  final VoidCallback? onTap,
  final VoidCallback? onLongPress,
  final bool muted = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return Semantics(
      header: true,
      button: onTap != null || onLongPress != null,
      expanded: onTap == null ? null : open,
      child: Material(
        color: colors.surface,
        child: InkWell(
          onTap: onTap,
          onLongPress: onLongPress,
          child: Container(
            constraints: const BoxConstraints(minHeight: 44),
            padding: const .fromLTRB(16, 8, 16, 0),
            child: Row(
              spacing: 8,
              children: [
                Expanded(
                  child: Text(
                    title,
                    style: TextTheme.of(context).labelLarge!
                        .copyWith(color: colors.onSurfaceVariant),
                  ),
                ),
                if (muted)
                  Icon(
                    LucideIcons.bellOff,
                    size: 16,
                    color: colors.onSurfaceVariant,
                    semanticLabel: 'Muted',
                  ),
                if (onTap != null)
                  AnimatedRotation(
                    turns: open ? 0 : -.25,
                    duration: MediaQuery.reduceMotionOf(context)
                        ? .zero
                        : const Duration(milliseconds: 150),
                    child: Icon(LucideIcons.chevronDown, size: 16, color: colors.onSurfaceVariant),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class const ChannelTile(final ChannelRow row, {super.key}) extends StatelessWidget {
  static final _of = Expando<ChannelTile>();

  /// The same one for the same row, which is then not drawn again.
  static ChannelTile of(ChannelRow row) => _of[row] ??= ChannelTile(row);

  @override
  Widget build(BuildContext context) {
    final drafted = Core.watch(context, #draft, (core) => core.draft(row.id, '') != null);
    return Opacity(
      opacity: row.muted ? .6 : 1,
      child: OpenBeside(
        row,
        child: HomeRow(
          icon: switch (row.kind) {
            // As on the desktop and in Mattermost.
            _ when drafted => LucideIcons.pencil,
            .public => LucideIcons.hash,
            .private => LucideIcons.lock,
            .group => LucideIcons.users,
            .direct => LucideIcons.userRound,
          },
          picture: switch (row.userId) {
            final userId? when !drafted => PresenceAvatar(
              userId: userId,
              name: row.name,
              presence: row.presence,
              size: 24,
            ),
            _ => null,
          },
          label: row.isMe ? '${row.name} (you)' : row.name,
          status: row.status,
          about: [
            ?presenceWord(row.presence),
            if (row.kind == .private) 'Private',
            if (row.muted) 'Muted',
            if (drafted) 'Draft',
          ],
          strong: row.unread || row.mentions > 0,
          badge: row.mentions > 0 ? MentionBadge(row.mentions) : null,
          tag: row.tag,
          onTap: () => openConversation(context, row),
          onLongPress: () => showChannelMenu(context, row),
        ),
      ),
    );
  }
}

/// Direct and group messages, newest first.
class const MessagesTab({super.key}) extends StatefulWidget {
  @override
  State<MessagesTab> createState() => _MessagesTabState();
}

class _MessagesTabState extends State<MessagesTab> {
  String _filter = '';

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final rows = core.messages.named(_filter);
    final others = othersNamed(core, _filter, rows);
    return Screen(
      appBar: AppBar(
        title: Text('Messages', style: TextTheme.of(context).headlineMedium),
        actions: const [NewMessageButton()],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search people',
            onChanged: (text) {
              if (_filter.isEmpty && text.isNotEmpty) needPeople(core);
              setState(() => _filter = text.toLowerCase());
            },
          ),
          Expanded(
            child: core.messages.isEmpty && !core.loaded && !core.needsMfa
                ? const Center(child: CircularProgressIndicator.adaptive())
                : rows.isEmpty && others.isEmpty
                ? _filter.isEmpty
                      ? const EmptyNote('No messages yet.')
                      : core.people == null
                      ? const SizedBox.shrink()
                      : const EmptyNote('Nobody has that name.')
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    padding: rowsPadding(context),
                    itemCount: rows.length + others.length,
                    itemBuilder: (context, index) => index < rows.length
                        ? MessageTile.of(rows[index])
                        : _OtherPerson(others[index - rows.length]),
                  ),
          ),
        ],
      ),
    );
  }
}

/// Someone a search found whom the user has no messages with yet.
class const _OtherPerson(final PersonRow person) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      PersonTile(person, large: true, onTap: () => messagePerson(context, person.id));
}

/// A direct or group message, with the last thing said in it.
class const MessageTile(final ChannelRow row, {super.key}) extends StatefulWidget {
  static final _of = Expando<(int, MessageTile)>();

  /// The same one for the same row, which is then not drawn again. The next day
  /// "Today" is another.
  static MessageTile of(ChannelRow row) {
    final today = DateTime.now().day;
    if (_of[row] case (final day, final tile) when day == today) return tile;
    final tile = MessageTile(row);
    _of[row] = (today, tile);
    return tile;
  }

  @override
  State<MessageTile> createState() => _MessageTileState();
}

class _MessageTileState extends State<MessageTile> {
  Timer? _later;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _askPreview();
  }

  @override
  void didUpdateWidget(MessageTile old) {
    super.didUpdateWidget(old);
    if (old.row.id != widget.row.id) _askPreview();
  }

  /// Asks for the last message where the phone has none, but not for all the
  /// conversations that fly by.
  void _askPreview() {
    _later?.cancel();
    if (widget.row.preview.isNotEmpty || widget.row.lastPostAt == 0) return;
    if (Scrollable.recommendDeferredLoadingForContext(context)) {
      _later = Timer(const Duration(milliseconds: 200), _askPreview);
    } else {
      unawaited(loadPreview(channelId: widget.row.id));
    }
  }

  @override
  void dispose() {
    _later?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final row = widget.row;
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final strong = row.unread || row.mentions > 0;
    return Semantics(
      button: true,
      value: presenceWord(row.presence),
      label: strong ? 'Unread' : null,
      child: OpenBeside(
        row,
        child: InkWell(
          onTap: () => openConversation(context, row),
          onLongPress: () => showChannelMenu(context, row),
          child: Container(
            constraints: const BoxConstraints(minHeight: 72),
            padding: const .symmetric(horizontal: 16, vertical: 8),
            child: Row(
              spacing: 12,
              children: [
                if (row.userId case final userId?)
                  PresenceAvatar(userId: userId, name: row.name, presence: row.presence)
                else
                  CircleAvatar(
                    radius: 20,
                    backgroundColor: colors.surfaceContainer,
                    child: Icon(LucideIcons.users, size: 20, color: colors.onSurfaceVariant),
                  ),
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
                            child: Tagged(
                              row.tag,
                              WithStatus(
                                row.status,
                                Text(
                                  row.isMe ? '${row.name} (you)' : row.name,
                                  overflow: .ellipsis,
                                  style: text.bodyLarge!.copyWith(
                                    fontWeight: strong ? .w600 : .w400,
                                  ),
                                ),
                              ),
                            ),
                          ),
                          if (row.lastPostAt > 0)
                            ConstrainedBox(
                              constraints: const BoxConstraints(maxWidth: 120),
                              child: Text(
                                Moment(row.lastPostAt).short(context),
                                textAlign: .end,
                                style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                              ),
                            ),
                        ],
                      ),
                      // Also while it is on its way, or the name would move.
                      if (row.preview.isNotEmpty || row.lastPostAt > 0 || strong)
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(
                              child: Text.rich(
                                TextSpan(
                                  children: [
                                    if (row.previewBot) BotTag.span,
                                    ...emojiSized(row.preview, text.bodyMedium!),
                                  ],
                                ),
                                maxLines: 1,
                                overflow: .ellipsis,
                                strutStyle: .fromTextStyle(
                                  text.bodyMedium!,
                                  forceStrutHeight: true,
                                ),
                                style: text.bodyMedium!.copyWith(
                                  color: strong ? null : colors.onSurfaceVariant,
                                ),
                              ),
                            ),
                            UnreadMark(mentions: row.mentions, unread: row.unread),
                          ],
                        ),
                    ],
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

/// Why nothing new comes from a server that wants multi-factor authentication
/// first.
class const _MfaNeeded() extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .all(16),
    child: Column(
      crossAxisAlignment: .stretch,
      spacing: 16,
      children: [
        const Text(
          'This server requires multi-factor authentication. Set it up to see your teams and '
          'messages.',
        ),
        FilledButton(
          onPressed: () => _push(context, const MfaScreen()),
          child: const Text('Set up'),
        ),
      ],
    ),
  );
}
