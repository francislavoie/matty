import 'dart:async';

import 'package:flutter/foundation.dart' show clampDouble;
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'files.dart';
import 'form.dart';
import 'groups.dart';
import 'hooks.dart';
import 'lists.dart';
import 'parts.dart';
import 'servers.dart';
import 'sign_in.dart';
import 'src/rust/api/rows.dart';
import 'theme.dart';
import 'src/rust/api/teams.dart' as rust;

/// How long a list may take before its screen opens without it.
const _patience = Duration(milliseconds: 400);

Future<void> _push(BuildContext context, Widget screen) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));

void _say(BuildContext context, String text) => ScaffoldMessenger.of(context)
  ..hideCurrentSnackBar()
  ..showSnackBar(SnackBar(content: Text(text)));

/// The user's teams, to go to one with a tap, and where something is unread.
class const TeamBar({super.key}) extends StatefulWidget {
  @override
  State<TeamBar> createState() => _TeamBarState();
}

class _TeamBarState extends State<TeamBar> {
  final _scroll = ScrollController();
  final _tabs = <String, GlobalKey>{};

  /// The open team, and how many there were when it was last brought in sight.
  (String?, int)? _open;

  /// The nearest team past either end of the bar with something unread, which
  /// could not be seen otherwise, and whether it is mentions.
  (String, bool)? _before, _after;

  @override
  void initState() {
    super.initState();
    _scroll.addListener(_look);
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  void _look() {
    final bar = context.findRenderObject();
    if (bar is! RenderBox || !bar.hasSize) return;
    (String, bool)? before, after;
    for (final TeamTab(:id, :unread, :mentions) in Core.read(context).teams) {
      if (!unread && mentions == 0) continue;
      if (_tabs[id]?.currentContext?.findRenderObject() case final RenderBox tab when tab.hasSize) {
        // Its mark is on its icon.
        final mark = tab.localToGlobal(const Offset(_TeamTab.iconEnd, 0), ancestor: bar).dx;
        if (mark < 24) before = (id, mentions > 0);
        if (mark > bar.size.width + 4) after ??= (id, mentions > 0);
      }
    }
    if ((before, after) != (_before, _after)) {
      setState(() {
        _before = before;
        _after = after;
      });
    }
  }

  /// Brings a team in sight, with some of the next one. One that is in sight
  /// already stays where it is.
  void _show(String? id, {bool still = false}) {
    final tab = _tabs[id]?.currentContext?.findRenderObject();
    final bar = context.findRenderObject();
    if (tab is! RenderBox || bar is! RenderBox) return;
    final left = tab.localToGlobal(Offset.zero, ancestor: bar).dx - 48;
    final right = left + tab.size.width + 96 - bar.size.width;
    final by = left < 0
        ? left
        : right > 0
        ? right
        : 0.0;
    final place = _scroll.position;
    final to = clampDouble(place.pixels + by, place.minScrollExtent, place.maxScrollExtent);
    if (to == place.pixels) return;
    if (still || MediaQuery.reduceMotionOf(context)) return place.jumpTo(to);
    place.animateTo(to, duration: Durations.medium2, curve: Easing.standard);
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final open = (core.teamId, core.teams.length);
      if (_open != open) {
        // Only a change the user makes is seen to move.
        _show(core.teamId, still: _open?.$2 != open.$2);
        _open = open;
      }
      _look();
    });
    return Stack(
      fit: .passthrough,
      children: [
        SingleChildScrollView(
          controller: _scroll,
          scrollDirection: .horizontal,
          padding: const .symmetric(horizontal: 8),
          child: Row(
            children: [
              for (final team in core.teams)
                _TeamTab(
                  team,
                  key: _tabs[team.id] ??= GlobalKey(),
                  chosen: team.id == core.teamId,
                  onTap: () => core.showTeam(team.id),
                ),
            ],
          ),
        ),
        if (_before case (final id, final mentions))
          Positioned(left: 0, child: _More(mentions, left: true, onTap: () => _show(id))),
        if (_after case (final id, final mentions))
          Positioned(right: 0, child: _More(mentions, onTap: () => _show(id))),
      ],
    );
  }
}

/// Leads to a team past the end of the bar with something unread.
class const _More(final bool mentions, {final bool left = false, required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final (end, start) = left
        ? (Alignment.centerLeft, Alignment.centerRight)
        : (Alignment.centerRight, Alignment.centerLeft);
    return Semantics(
      button: true,
      label: 'More unread teams',
      child: GestureDetector(
        behavior: .opaque,
        onTap: onTap,
        child: Container(
          width: 56,
          height: 44,
          alignment: end,
          padding: const .symmetric(horizontal: 12),
          decoration: BoxDecoration(
            gradient: LinearGradient(
              begin: start,
              end: end,
              colors: [colors.surface.withValues(alpha: 0), colors.surface],
              stops: const [0, .4],
            ),
          ),
          child: Badge(
            smallSize: 8,
            backgroundColor: mentions ? colors.error : colors.primary,
            child: Icon(
              left ? LucideIcons.chevronLeft : LucideIcons.chevronRight,
              size: 16,
              color: colors.onSurfaceVariant,
            ),
          ),
        ),
      ),
    );
  }
}

class const _TeamTab(
  final TeamTab team, {
  super.key,
  required final bool chosen,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  static const _padding = 8.0, _icon = 24.0;

  /// How far in its icon ends.
  static const iconEnd = _padding + _icon;

  /// As wide whether it is [chosen] or not, and whatever is unread in it, or
  /// the ones after it would move.
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final TeamTab(:id, :name, :unread, :mentions) = team;
    final behind = chosen ? colors.surfaceContainer : colors.surface;
    final strong = chosen || unread || mentions > 0;
    return Semantics(
      button: true,
      selected: chosen,
      child: GestureDetector(
        behavior: .opaque,
        onTap: onTap,
        child: Padding(
          padding: const .symmetric(vertical: aroundPill),
          child: Container(
            constraints: const BoxConstraints(minHeight: 32),
            padding: const .symmetric(horizontal: _padding),
            decoration: ShapeDecoration(
              color: behind,
              shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
            ),
            child: Row(
              mainAxisSize: .min,
              spacing: 8,
              children: [
                Stack(
                  clipBehavior: .none,
                  children: [
                    TeamTile(id, name, size: _icon),
                    // Its channels are below, with marks of their own.
                    if (!chosen && strong)
                      Positioned(
                        top: -6,
                        right: -6,
                        child: Container(
                          padding: const .all(2),
                          decoration: ShapeDecoration(color: behind, shape: const StadiumBorder()),
                          child: UnreadMark(mentions: mentions, unread: unread, small: true),
                        ),
                      ),
                  ],
                ),
                ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 140),
                  child: Text(
                    name,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: TextTheme.of(context).labelLarge!
                        .copyWith(color: strong ? null : colors.onSurfaceVariant),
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

/// The user's servers, to go to another, and what they may do with the open
/// team.
Future<void> showTeamMenu(BuildContext context) => showSheet(context, (sheet, close) {
  final core = Core.of(sheet);
  final MattyCore(:teams, :teamId, :rights, :groups, :accounts) = core;
  final here = accounts.current;
  final team = teams.where((team) => team.id == teamId).firstOrNull;
  return [
    // The demo has none.
    if (accounts.all.isNotEmpty) ...[
      const SheetTitle('Servers'),
      for (final server in accounts.all)
        Semantics(
          selected: server == here,
          child: SheetAction(
            server == here ? LucideIcons.check : LucideIcons.server,
            server.name,
            strong: server != here && core.isUnread(server),
            trailing: server == here
                ? null
                : UnreadMark(mentions: core.mentionsOn(server), unread: core.isUnread(server)),
            onTap: () => close(() => server == here ? null : openServer(context, server)),
          ),
        ),
      SheetAction(
        LucideIcons.plus,
        'Add a server',
        onTap: () => close(() => _push(context, const ServerScreen(adding: true))),
      ),
      const Divider(),
      const SizedBox(height: 8),
    ],
    if (team != null) ...[
      SheetTitle(team.name),
      for (final (icon, label, act) in [
        (LucideIcons.checkCheck, 'Mark all as read', () => _readAll(context, team)),
        if (rights.browse) (LucideIcons.hash, 'Browse channels', () => openBrowse(context)),
        (LucideIcons.users, 'People', () => _openPeople(context, team)),
        if (rights.invite) (LucideIcons.userPlus, 'Invite people', () => openInvite(context, team)),
        if (groups != null)
          (LucideIcons.atSign, 'User groups', () => _push(context, const GroupsScreen())),
        if (rights.integrate)
          (LucideIcons.webhook, 'Integrations', () => openIntegrations(context, team.id)),
        if (rights.manage)
          (LucideIcons.settings, 'Team settings', () => _openSettings(context, team)),
        if (rights.joinTeams) (LucideIcons.plus, 'Join another team', () => openJoinTeam(context)),
      ])
        SheetAction(icon, label, onTap: () => close(act)),
      if (rights.leave)
        SheetAction(
          LucideIcons.logOut,
          'Leave team',
          danger: true,
          onTap: () => close(() => _leave(context, team)),
        ),
    ],
  ];
});

Future<void> _readAll(BuildContext context, TeamTab team) async {
  final sure = await confirm(
    context,
    title: 'Mark all messages as read?',
    text:
        "This marks every message in ${team.name}'s channels, your direct messages and your "
        'threads as read.',
    action: 'Mark all read',
    danger: false,
  );
  if (sure) unawaited(rust.markTeamRead());
}

Future<void> _leave(BuildContext context, TeamTab team) async {
  final sure = await confirm(
    context,
    title: 'Leave ${team.name}?',
    text: "You'll leave all of its channels. To come back, join it again or ask for an invite.",
    action: 'Leave team',
  );
  if (sure) unawaited(rust.leaveTeam(teamId: team.id));
}

Future<void> _openPeople(BuildContext context, TeamTab team) async {
  final core = Core.read(context);
  unawaited(rust.loadTeamPeople(teamId: team.id));
  await core.until(() => core.members.containsKey(team.id), _patience);
  if (context.mounted) await _push(context, TeamPeopleScreen(team));
}

/// Opens what brings people into a team.
Future<void> openInvite(BuildContext context, TeamTab team) async {
  final core = Core.read(context);
  core.invitable.remove(team.id);
  unawaited(rust.findInvitable(teamId: team.id));
  await core.until(() => core.invitable.containsKey(team.id), _patience);
  if (context.mounted) await _push(context, InviteScreen(team));
}

Future<void> _openSettings(BuildContext context, TeamTab team) async {
  final core = Core.read(context);
  core.teamAbout.remove(team.id);
  await openList(
    context,
    load: () => rust.loadTeam(teamId: team.id),
    ready: () => core.teamAbout.containsKey(team.id),
    builder: (_) => TeamSettingsScreen(team),
  );
}

/// Opens the list of teams the user can join.
Future<void> openJoinTeam(BuildContext context) async {
  final core = Core.read(context);
  core.joinable = null;
  unawaited(rust.browseTeams());
  await core.until(() => core.joinable != null, _patience);
  if (context.mounted) await _push(context, const JoinTeamScreen());
}

/// What Home says to someone who is in no team.
class const NoTeams({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final canJoin = Core.of(context).rights.joinTeams;
    return Column(
      mainAxisAlignment: .center,
      children: [
        EmptyNote(
          canJoin
              ? 'You are not in a team yet. Join one, or ask someone at work to invite you.'
              : 'You are not in a team yet. Ask someone at work to invite you.',
          padding: const .fromLTRB(32, 32, 32, 16),
        ),
        if (canJoin)
          FilledButton(onPressed: () => openJoinTeam(context), child: const Text('Join a team')),
      ],
    );
  }
}

/// Shows a team as soon as the user is in it.
mixin _JoinsTeams<T extends StatefulWidget> on State<T> {
  late final StreamSubscription<String> _joined;

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _joined = core.teamJoined.stream.listen((id) {
      if (!mounted) return;
      core.showTeam(id);
      Navigator.popUntil(context, (route) => route.isFirst);
    });
  }

  @override
  void dispose() {
    _joined.cancel();
    super.dispose();
  }
}

/// The teams anyone on the server can join. [openJoinTeam] opens it.
class const JoinTeamScreen({super.key}) extends StatefulWidget {
  @override
  State<JoinTeamScreen> createState() => _JoinTeamScreenState();
}

class _JoinTeamScreenState extends State<JoinTeamScreen> with Waits, _JoinsTeams {
  String _filter = '';

  /// The team being joined.
  String? _joining;

  void _join(rust.JoinableTeam team) {
    if (_joining != null && !failed) return;
    rust.joinTeam(teamId: team.id);
    setState(() {
      _joining = team.id;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    final all = Core.of(context).joinable;
    final rows = [
      for (final team in all ?? const <rust.JoinableTeam>[])
        if ('${team.name} ${team.about}'.toLowerCase().contains(_filter)) team,
    ];
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Join a team')),
      body: Column(
        children: [
          SearchBox(
            'Search teams',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          SettingRow(
            LucideIcons.link,
            'Join with an invite link',
            onTap: () => _push(context, const JoinByLinkScreen()),
          ),
          if (Core.of(context).rights.createTeams)
            SettingRow(
              LucideIcons.plus,
              'Create a team',
              onTap: () => _push(context, const CreateTeamScreen()),
            ),
          const Divider(),
          Expanded(
            child: switch (rows) {
              _ when all == null => waiting(),
              [] => SingleChildScrollView(
                child: EmptyNote(
                  _filter.isEmpty
                      ? 'No other teams are open to join. Ask a team admin for an invite link.'
                      : 'No team has that name.',
                ),
              ),
              _ => ListView.builder(
                keyboardDismissBehavior: .onDrag,
                padding: rowsPadding(context),
                itemCount: rows.length,
                itemBuilder: (context, index) => _JoinableTile(
                  rows[index],
                  joining: !failed && _joining == rows[index].id,
                  onTap: () => _join(rows[index]),
                ),
              ),
            },
          ),
        ],
      ),
    );
  }
}

class const _JoinableTile(
  final rust.JoinableTeam team, {
  required final bool joining,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return ListTile(
      minTileHeight: 60,
      title: Text(team.name, style: text.bodyLarge),
      subtitle: team.about.isEmpty ? null : Text(team.about, maxLines: 2, overflow: .ellipsis),
      trailing: joining
          ? const SizedBox.square(
              dimension: 20,
              child: CircularProgressIndicator.adaptive(strokeWidth: 2),
            )
          : Text('Join', style: text.labelLarge!.copyWith(color: ColorScheme.of(context).primary)),
      onTap: onTap,
    );
  }
}

/// Joins the team of an invite link.
class const JoinByLinkScreen({super.key, final String? link}) extends StatefulWidget {
  @override
  State<JoinByLinkScreen> createState() => _JoinByLinkScreenState();
}

class _JoinByLinkScreenState extends State<JoinByLinkScreen> with Waits, _JoinsTeams {
  late final _link = TextEditingController(text: widget.link);
  String? _problem;
  bool _joining = false;

  @override
  void dispose() {
    _link.dispose();
    super.dispose();
  }

  void _join() {
    if (_joining && !failed || _link.text.trim().isEmpty) return;
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    final problem = rust.joinTeamByLink(link: _link.text);
    setState(() {
      _problem = problem;
      _joining = problem == null;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(titleSpacing: 0, title: const Text('Join with a link'), bottom: const BarLine()),
    body: ListView(
      padding: pagePadding(context),
      children: [
        LabeledField(
          label: 'Invite link',
          controller: _link,
          hint: 'Paste an invite link',
          keyboard: .url,
          action: .go,
          autofocus: widget.link == null,
          problem: _problem,
          note: widget.link == null ? 'Someone in the team can copy it for you.' : null,
          onChanged: (_) => setState(() => _problem = null),
          onSubmitted: _join,
        ),
        const SizedBox(height: 16),
        MainButton('Join team', busy: _joining && !failed, onPressed: _join),
      ],
    ),
  );
}

/// Makes a team, which opens once it is there.
class const CreateTeamScreen({super.key}) extends StatefulWidget {
  @override
  State<CreateTeamScreen> createState() => _CreateTeamScreenState();
}

class _CreateTeamScreenState extends State<CreateTeamScreen> with Waits, _JoinsTeams, ForAccount {
  final _name = TextEditingController();
  String? _problem;
  bool _creating = false;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _create() {
    if (_creating && !failed) return;
    final problem = rust.teamNameProblem(name: _name.text);
    if (problem == null) {
      if (!mayGo('Create it again.')) return;
      ScaffoldMessenger.of(context).removeCurrentSnackBar();
      rust.createTeam(account: account, name: _name.text);
    }
    setState(() {
      _problem = problem;
      _creating = problem == null;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(titleSpacing: 0, title: const Text('Create a team'), bottom: const BarLine()),
    body: ListView(
      padding: pagePadding(context),
      children: [
        LabeledField(
          label: 'Team name',
          controller: _name,
          words: true,
          action: .done,
          autofocus: true,
          problem: _problem,
          note: 'You can invite people once it is there.',
          onChanged: (_) => setState(() => _problem = null),
          onSubmitted: _create,
        ),
        const SizedBox(height: 16),
        MainButton('Create team', busy: _creating && !failed, onPressed: _create),
      ],
    ),
  );
}

/// What a team is called, what it is for and who can join it.
class const TeamSettingsScreen(final TeamTab team, {super.key}) extends StatefulWidget {
  @override
  State<TeamSettingsScreen> createState() => _TeamSettingsScreenState();
}

class _TeamSettingsScreenState extends State<TeamSettingsScreen> with Waits, ForAccount {
  static final _longest = rust.longestTeamAbout();
  final _name = TextEditingController();
  final _about = TextEditingController();
  final _domains = TextEditingController();

  /// What the boxes were filled with.
  rust.TeamAbout? _shown;
  bool _saving = false;
  bool _sendingIcon = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final latest = Core.of(context).teamAbout[widget.team.id];
    if (latest == null) return;
    final before = _shown;
    // What the user has typed meanwhile stays.
    if (before == null || _name.text == before.name) _name.text = latest.name;
    if (before == null || _about.text == before.about) _about.text = latest.about;
    if (before == null || _domains.text == before.domains) _domains.text = latest.domains;
    _shown = latest;
  }

  @override
  void dispose() {
    _name.dispose();
    _about.dispose();
    _domains.dispose();
    super.dispose();
  }

  String? get _nameProblem => rust.teamNameProblem(name: _name.text);
  bool get _tooLong => _about.text.trim().characters.length > _longest;

  Future<void> _save() async {
    if (_saving || !mayGo('Change it again.')) return;
    final core = Core.read(context);
    final before = _shown;
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    rust.changeTeam(
      account: account,
      teamId: widget.team.id,
      name: _name.text,
      about: _about.text,
      domains: _domains.text,
    );
    setState(() => _saving = true);
    bool there() => !identical(core.teamAbout[widget.team.id], before);
    await core.refused(() => !mounted || there(), const Duration(seconds: 30));
    if (!mounted) return;
    if (there()) return Navigator.pop(context);
    setState(() => _saving = false);
  }

  /// Changes the icon at once, apart from Save.
  Future<void> _changeIcon() async {
    final core = Core.read(context);
    final teamId = widget.team.id;
    final before = core.teamIcons[teamId];
    final picked = await pickPicture(
      context,
      title: 'Team icon',
      remove: 'Remove icon',
      removable: before != null,
    );
    if (picked == null || !mayGo('Change the icon again.')) return;
    if (picked.bytes.isEmpty) {
      await rust.removeTeamIcon(account: account, teamId: teamId);
    } else {
      await rust.setTeamIcon(
        account: account,
        teamId: teamId,
        bytes: picked.bytes,
        name: picked.name,
      );
    }
    if (!mounted) return;
    setState(() => _sendingIcon = true);
    await core.refused(
      () => !mounted || !identical(core.teamIcons[teamId], before),
      const Duration(seconds: 20),
    );
    if (mounted) setState(() => _sendingIcon = false);
  }

  Future<void> _replaceLink() async {
    final sure = await confirm(
      context,
      title: 'Replace the invite link?',
      text: 'The old link stops working. People who are in the team stay in it.',
      action: 'Replace link',
    );
    if (sure) unawaited(rust.replaceInviteLink(teamId: widget.team.id));
  }

  @override
  Widget build(BuildContext context) {
    final about = _shown;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Team settings'),
        bottom: const BarLine(),
        actions: [
          ListenableBuilder(
            listenable: Listenable.merge([_name, _about]),
            builder: (context, _) => BarButton(
              'Save',
              onPressed: about == null || _saving || _nameProblem != null || _tooLong
                  ? null
                  : _save,
            ),
          ),
        ],
      ),
      body: about == null
          ? waiting()
          : ListenableBuilder(
              listenable: Listenable.merge([_name, _about]),
              builder: (context, _) => ListView(
                keyboardDismissBehavior: .onDrag,
                padding: rowsPadding(context, top: 16),
                children: [
                  Padding(
                    padding: const .symmetric(horizontal: 16),
                    child: Column(
                      crossAxisAlignment: .stretch,
                      spacing: 16,
                      children: [
                        Row(
                          spacing: 12,
                          children: [
                            TeamTile(about.id, about.name, size: 56),
                            TextButton(
                              onPressed: _sendingIcon ? null : _changeIcon,
                              child: Text(_sendingIcon ? 'Changing icon' : 'Change icon'),
                            ),
                          ],
                        ),
                        LabeledField(
                          label: 'Team name',
                          controller: _name,
                          words: true,
                          action: .next,
                          problem: _nameProblem,
                        ),
                        LabeledField(
                          label: 'What it is for (optional)',
                          controller: _about,
                          sentences: true,
                          action: .next,
                          problem: _tooLong ? 'Use at most $_longest characters.' : null,
                        ),
                        LabeledField(
                          label: 'Allowed email domains (optional)',
                          controller: _domains,
                          hint: 'Any email address',
                          keyboard: .url,
                          action: .done,
                          note:
                              'Only people with an address at one of these can join. Put commas '
                              'between them.',
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(height: 16),
                  const Divider(),
                  Setting(
                    icon: LucideIcons.doorOpen,
                    title: 'Anyone on the server can join',
                    about: about.synced
                        ? "Linked groups add and remove this team's people."
                        : 'When off, people need an invite.',
                    value: about.open,
                    onChanged: about.synced
                        ? null
                        : (open) => rust.openTeam(teamId: about.id, open: open),
                  ),
                  if (about.link case final link?) ...[
                    SettingRow(
                      LucideIcons.link,
                      'Copy invite link',
                      leads: false,
                      onTap: () {
                        Clipboard.setData(ClipboardData(text: link));
                        _say(context, 'Invite link copied');
                      },
                    ),
                    SettingRow(
                      LucideIcons.refreshCw,
                      'Replace invite link',
                      leads: false,
                      onTap: _replaceLink,
                    ),
                  ],
                ],
              ),
            ),
    );
  }
}

/// Everyone in a team.
class const TeamPeopleScreen(final TeamTab team, {super.key}) extends StatefulWidget {
  @override
  State<TeamPeopleScreen> createState() => _TeamPeopleScreenState();
}

class _TeamPeopleScreenState extends State<TeamPeopleScreen> with Waits {
  String _filter = '';

  Future<void> _remove(PersonRow person) async {
    final sure = await confirm(
      context,
      title: 'Remove ${person.name}?',
      text: 'They leave ${widget.team.name} and all of its channels.',
      action: 'Remove',
    );
    if (sure) unawaited(rust.removeFromTeam(teamId: widget.team.id, userId: person.id));
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final rights = core.rights;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.team.name),
        actions: [
          if (rights.invite)
            IconButton(
              tooltip: 'Invite people',
              onPressed: () => openInvite(context, widget.team),
              icon: const Icon(LucideIcons.userPlus, size: 24),
            ),
        ],
      ),
      body: PeopleList(
        core.members[widget.team.id],
        waiting: waiting,
        filter: _filter,
        nobody: 'Nobody is in this team.',
        onFilter: (text) => setState(() => _filter = text),
        row: (person) => PersonTile(
          person,
          onTap: () {
            final manages = rights.manage && person.id != core.me?.id;
            showPerson(
              context,
              person,
              place: 'team',
              onAdmin: manages
                  ? () => rust.setTeamAdmin(
                      teamId: widget.team.id,
                      userId: person.id,
                      admin: !person.admin,
                    )
                  : null,
              onRemove: manages ? () => _remove(person) : null,
            );
          },
        ),
      ),
    );
  }
}

/// Adds people who are on the server to a team, and invites others with a link
/// or by email.
class const InviteScreen(final TeamTab team, {super.key}) extends StatefulWidget {
  @override
  State<InviteScreen> createState() => _InviteScreenState();
}

class _InviteScreenState extends State<InviteScreen> with Waits {
  final _chosen = <String>{};
  late final StreamSubscription<CoreEvent_Invited> _invited;
  String _filter = '';
  bool _adding = false;

  @override
  void initState() {
    super.initState();
    _invited = Core.read(context).invited.stream.listen((done) {
      if (!mounted || !_adding) return;
      final added = done.sent == 1 ? '1 person added' : '${done.sent} people added';
      _say(context, [if (done.sent > 0) added, ...done.refused].join('\n'));
      // Also closes the screen for emails, if it was opened meanwhile.
      Navigator.of(context)
        ..popUntil((route) => route == ModalRoute.of(context))
        ..pop();
    });
  }

  @override
  void dispose() {
    _invited.cancel();
    super.dispose();
  }

  void _add() {
    rust.addToTeam(teamId: widget.team.id, userIds: _chosen.toList());
    setState(() {
      _adding = true;
      failed = false;
    });
  }

  @override
  Widget build(BuildContext context) {
    final found = Core.of(context).invitable[widget.team.id];
    final busy = _adding && !failed;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Invite people'),
        actions: [
          BarButton(
            _chosen.isEmpty ? 'Add' : 'Add ${_chosen.length}',
            onPressed: _chosen.isEmpty || busy ? null : _add,
          ),
        ],
      ),
      body: found == null
          ? waiting()
          : Column(
              children: [
                if (found.link case final link?)
                  SettingRow(
                    LucideIcons.link,
                    'Copy invite link',
                    leads: false,
                    onTap: () {
                      Clipboard.setData(ClipboardData(text: link));
                      _say(context, 'Invite link copied');
                    },
                  ),
                if (found.byEmail)
                  SettingRow(
                    LucideIcons.mail,
                    'Invite by email',
                    onTap: () => _push(context, InviteByEmailScreen(widget.team)),
                  ),
                if (found.guests)
                  SettingRow(
                    LucideIcons.userPlus,
                    'Invite guests by email',
                    onTap: () => _push(context, InviteByEmailScreen(widget.team, guests: true)),
                  ),
                Expanded(
                  child: PeopleList(
                    found.rows,
                    waiting: waiting,
                    filter: _filter,
                    nobody: 'Everyone on the server is already in this team.',
                    onFilter: (text) => setState(() => _filter = text),
                    row: (person) => PersonTile(
                      person,
                      chosen: _chosen.contains(person.id),
                      onTap: () => setState(() {
                        if (!_chosen.remove(person.id)) _chosen.add(person.id);
                      }),
                    ),
                  ),
                ),
              ],
            ),
    );
  }
}

/// Sends people who are not on the server an email with a link to join, all of
/// a team or as [guests] a few of its channels.
class const InviteByEmailScreen(final TeamTab team, {super.key, final bool guests = false})
    extends StatefulWidget {
  @override
  State<InviteByEmailScreen> createState() => _InviteByEmailScreenState();
}

class _InviteByEmailScreenState extends State<InviteByEmailScreen> with Waits, ForAccount {
  final _addresses = TextEditingController();
  final _message = TextEditingController();
  var _channels = const <ChannelRow>[];
  String? _noChannel;
  late final StreamSubscription<CoreEvent_Invited> _invited;
  String? _problem;
  bool _sending = false;

  @override
  void initState() {
    super.initState();
    _invited = Core.read(context).invited.stream.listen((done) {
      if (!mounted || !_sending) return;
      if (done.sent > 0) {
        _say(context, done.sent == 1 ? 'Invite sent' : '${done.sent} invites sent');
      }
      if (done.refused.isEmpty) {
        Navigator.pop(context);
      } else {
        setState(() {
          _sending = false;
          _problem = done.refused.join('\n');
        });
      }
    });
  }

  @override
  void dispose() {
    _invited.cancel();
    _addresses.dispose();
    _message.dispose();
    super.dispose();
  }

  void _send() {
    final nobody = rust.countAddresses(text: _addresses.text) == 0;
    final nowhere = widget.guests && _channels.isEmpty;
    if (nobody || nowhere) {
      setState(() {
        _problem = nobody ? 'Enter an email address, such as ada@example.com.' : null;
        _noChannel = nowhere ? 'Choose at least one channel.' : null;
      });
      return;
    }
    if (!mayGo('Invite them again.')) return;
    final sent = rust.inviteByEmail(
      account: account,
      teamId: widget.team.id,
      addresses: _addresses.text,
      guestChannels: [for (final channel in _channels) channel.id],
      message: _message.text,
    );
    // The session ended just now.
    if (!sent) return;
    setState(() {
      _sending = true;
      _problem = null;
      failed = false;
    });
  }

  Future<void> _choose() async {
    final channels = await Navigator.push<List<ChannelRow>>(
      context,
      MaterialPageRoute(builder: (_) => _GuestChannelsScreen(widget.team, _channels)),
    );
    if (channels == null || !mounted) return;
    setState(() {
      _channels = channels;
      _noChannel = null;
    });
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: Text(widget.guests ? 'Invite guests' : 'Invite by email'),
      bottom: const BarLine(),
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: pagePadding(context),
      children: [
        LabeledField(
          label: 'Email addresses',
          controller: _addresses,
          long: true,
          autofocus: true,
          keyboard: .emailAddress,
          problem: _problem,
          note: 'Separate them with commas. Each gets an email with a link to join.',
          onChanged: (_) => setState(() => _problem = null),
        ),
        if (widget.guests) ...[
          const SizedBox(height: 16),
          Labeled(
            label: 'Channels',
            problem: _noChannel,
            note: 'Guests see only these, and cannot browse the rest of the team.',
            child: ChoiceBox(
              [for (final channel in _channels) channel.name].join(', '),
              hint: 'Choose channels',
              icon: LucideIcons.chevronRight,
              onTap: _choose,
            ),
          ),
          const SizedBox(height: 16),
          LabeledField(
            label: 'Message (optional)',
            controller: _message,
            long: true,
            sentences: true,
            note: 'Added to their email.',
          ),
        ],
        const SizedBox(height: 16),
        MainButton('Send invites', busy: _sending && !failed, onPressed: _send),
      ],
    ),
  );
}

/// Asks which channels guests are let into. Gives them all, or nothing.
class const _GuestChannelsScreen(final TeamTab team, final List<ChannelRow> chosen)
    extends StatefulWidget {
  @override
  State<_GuestChannelsScreen> createState() => _GuestChannelsScreenState();
}

class _GuestChannelsScreenState extends State<_GuestChannelsScreen> {
  late final _channels = rust.guestChannels(teamId: widget.team.id);
  late final _chosen = {for (final channel in widget.chosen) channel.id};
  String _filter = '';

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final rows = _channels.named(_filter);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Channels for guests'),
        actions: [
          BarButton(
            'Done',
            onPressed: () =>
                Navigator.pop(context, [..._channels.where((row) => _chosen.contains(row.id))]),
          ),
        ],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search channels',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Expanded(
            child: rows.isEmpty
                ? EmptyNote(
                    _filter.isEmpty
                        ? 'You are in no channels to let guests into.'
                        : 'No channel has that name.',
                  )
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    padding: rowsPadding(context),
                    itemCount: rows.length,
                    itemBuilder: (context, index) {
                      final ChannelRow(:id, :name, :kind) = rows[index];
                      final chosen = _chosen.contains(id);
                      return Semantics(
                        checked: chosen,
                        child: ListTile(
                          minTileHeight: 52,
                          leading: Icon(
                            kind == .private ? LucideIcons.lock : LucideIcons.hash,
                            size: 20,
                          ),
                          title: Text(name, style: TextTheme.of(context).bodyLarge),
                          trailing: Icon(
                            chosen ? LucideIcons.circleCheck : LucideIcons.circle,
                            size: 24,
                            color: chosen ? colors.primary : colors.outline,
                          ),
                          onTap: () => setState(() {
                            if (!_chosen.remove(id)) _chosen.add(id);
                          }),
                        ),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}
