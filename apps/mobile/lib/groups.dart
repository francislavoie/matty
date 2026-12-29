import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'form.dart';
import 'lists.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/groups.dart' as rust;
import 'src/rust/api/rows.dart';

/// How long a list may take before its screen opens without it.
const _patience = Duration(milliseconds: 400);

/// Opens a user group with who is in it.
Future<void> openGroup(BuildContext context, rust.GroupRow group) async {
  final core = Core.read(context);
  unawaited(rust.loadGroupPeople(groupId: group.id));
  await core.until(() => core.members.containsKey(group.id), _patience);
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => GroupScreen(group)));
}

enum _Showing { all, mine, archived }

/// The user groups of the server.
class const GroupsScreen({super.key}) extends StatefulWidget {
  @override
  State<GroupsScreen> createState() => _GroupsScreenState();
}

class _GroupsScreenState extends State<GroupsScreen> {
  String _filter = '';
  var _showing = _Showing.all;

  Future<void> _restore(rust.GroupRow group) async {
    final sure = await confirm(
      context,
      title: 'Restore ${group.name}?',
      text: '@${group.handle} mentions everyone in it again.',
      action: 'Restore',
      danger: false,
    );
    if (sure) unawaited(rust.archiveGroup(groupId: group.id, archive: false));
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final all = core.groups ?? const <rust.GroupRow>[];
    final hasArchived = all.any((group) => group.archived);
    final showing = _showing == .archived && !hasArchived ? _Showing.all : _showing;
    final rows = [
      for (final group in all)
        if (group.archived == (showing == .archived) &&
            (showing != .mine || group.mine) &&
            '${group.name.toLowerCase()} ${group.handle}'.contains(_filter))
          group,
    ];
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('User groups'),
        actions: [
          if (core.rights.createGroups)
            BarButton(
              'Create',
              onPressed: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => const GroupEditScreen(null)),
              ),
            ),
        ],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search groups',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Padding(
            padding: const .fromLTRB(16, 0, 16, 8),
            child: ChoiceBar(
              showing,
              choices: {
                _Showing.all: 'All',
                _Showing.mine: 'Mine',
                if (hasArchived) _Showing.archived: 'Archived',
              },
              onChanged: (showing) => setState(() => _showing = showing),
            ),
          ),
          const Divider(),
          Expanded(
            child: rows.isEmpty
                ? SingleChildScrollView(
                    child: EmptyNote(switch (showing) {
                      _ when _filter.isNotEmpty => 'No group has that name.',
                      .mine => "You're not in any groups.",
                      _ =>
                        'This server has no groups yet. A group lets you mention everyone in it '
                            'at once with its @name.',
                    }),
                  )
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    padding: rowsPadding(context),
                    itemCount: rows.length,
                    itemBuilder: (context, index) => _GroupTile(
                      rows[index],
                      onTap: () => rows[index].archived
                          ? _restore(rows[index])
                          : openGroup(context, rows[index]),
                    ),
                  ),
          ),
        ],
      ),
    );
  }
}

class const _GroupTile(final rust.GroupRow group, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return ListTile(
      minTileHeight: 60,
      leading: const Icon(LucideIcons.users, size: 20),
      title: Text(group.name, style: text.bodyLarge),
      subtitle: Text('@${group.handle}'),
      trailing: Text(
        group.archived ? 'Restore' : '${group.people}',
        semanticsLabel: group.archived ? null : '${group.people} people',
        style: group.archived
            ? text.labelLarge!.copyWith(color: ColorScheme.of(context).primary)
            : text.bodyMedium!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
      ),
      onTap: onTap,
    );
  }
}

/// Who is in a user group. [openGroup] opens it.
class const GroupScreen(final rust.GroupRow group, {super.key}) extends StatefulWidget {
  @override
  State<GroupScreen> createState() => _GroupScreenState();
}

class _GroupScreenState extends State<GroupScreen> with Waits {
  String _filter = '';

  Future<void> _archive(rust.GroupRow group) async {
    final sure = await confirm(
      context,
      title: 'Archive ${group.name}?',
      text: 'Then @${group.handle} no longer reaches anyone. You can restore it in User groups.',
      action: 'Archive',
    );
    if (!sure || !mounted) return;
    unawaited(rust.archiveGroup(groupId: group.id, archive: true));
    Navigator.pop(context);
  }

  void _more(rust.GroupRow group) => showActions(
    context,
    group.name,
    [
      (
        group.mine ? LucideIcons.logOut : LucideIcons.userPlus,
        group.mine ? 'Leave group' : 'Join group',
        () => rust.joinGroup(groupId: group.id, join: !group.mine),
      ),
      // What to change is not known before.
      if (Core.read(context).members.containsKey(group.id))
        (
          LucideIcons.pencil,
          'Edit group',
          () => Navigator.push(
            context,
            MaterialPageRoute<void>(builder: (_) => GroupEditScreen(group)),
          ),
        ),
    ],
    last: ('Archive group', () => _archive(group)),
  );

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final group =
        core.groups?.where((group) => group.id == widget.group.id).firstOrNull ?? widget.group;
    final text = TextTheme.of(context);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Column(
          crossAxisAlignment: .start,
          children: [
            Text(group.name, overflow: .ellipsis, style: text.titleMedium),
            Text(
              '@${group.handle}',
              overflow: .ellipsis,
              style: text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
            ),
          ],
        ),
        actions: [
          // The others follow a directory.
          if (group.custom)
            IconButton(
              tooltip: 'Group options',
              onPressed: () => _more(group),
              icon: const Icon(LucideIcons.ellipsis, size: 24),
            ),
        ],
      ),
      body: PeopleList(
        core.members[group.id],
        waiting: waiting,
        filter: _filter,
        nobody: 'Nobody is in this group.',
        onFilter: (text) => setState(() => _filter = text),
        row: (person) => PersonTile(person, onTap: () => showPerson(context, person)),
      ),
    );
  }
}

/// Makes a user group, or changes the names and people of one.
class const GroupEditScreen(final rust.GroupRow? group, {super.key}) extends StatefulWidget {
  @override
  State<GroupEditScreen> createState() => _GroupEditScreenState();
}

class _GroupEditScreenState extends State<GroupEditScreen> {
  late final _name = TextEditingController(text: widget.group?.name);
  late final _handle = TextEditingController(text: widget.group?.handle);

  /// Who is in it already.
  late final List<PersonRow> _before = [...?Core.read(context).members[widget.group?.id]];
  late final _chosen = {for (final person in _before) person.id};

  /// The user wrote a mention, so the name no longer suggests one.
  late bool _handleWritten = widget.group != null;
  bool _tried = false;
  String _filter = '';

  @override
  void initState() {
    super.initState();
    rust.loadPeople();
  }

  @override
  void dispose() {
    _name.dispose();
    _handle.dispose();
    super.dispose();
  }

  rust.GroupProblems get _problems =>
      rust.groupProblems(groupId: widget.group?.id, name: _name.text, handle: _handle.text);

  void _save() {
    final rust.GroupProblems(:name, :handle) = _problems;
    if (name != null || handle != null || _chosen.isEmpty) {
      setState(() => _tried = true);
      return;
    }
    rust.saveGroup(
      groupId: widget.group?.id,
      name: _name.text,
      handle: _handle.text,
      userIds: _chosen.toList(),
    );
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final problems = _tried ? _problems : null;
    final MattyCore(:me, people: others) = Core.of(context);
    final known = {for (final person in _before) person.id};
    final people = [
      ..._before,
      // The user comes first, as the list of others does not have them.
      if (me != null && !known.contains(me.id))
        PersonRow(
          id: me.id,
          username: me.username,
          name: me.name,
          presence: me.presence,
          bot: false,
          fullName: '',
          position: '',
          admin: false,
          guest: false,
          serverAdmin: false,
        ),
      for (final person in others ?? const <PersonRow>[])
        if (!known.contains(person.id)) person,
    ].named(_filter);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.group == null ? 'Create group' : 'Edit group'),
        bottom: const BarLine(),
        actions: [BarButton(widget.group == null ? 'Create' : 'Save', onPressed: _save)],
      ),
      body: CustomScrollView(
        keyboardDismissBehavior: .onDrag,
        slivers: [
          SliverPadding(
            padding: const .all(16),
            sliver: SliverToBoxAdapter(
              child: Column(
                crossAxisAlignment: .stretch,
                spacing: 16,
                children: [
                  LabeledField(
                    label: 'Name',
                    controller: _name,
                    words: true,
                    action: .next,
                    problem: problems?.name,
                    onChanged: (name) => setState(() {
                      if (!_handleWritten) _handle.text = rust.suggestHandle(name: name);
                    }),
                  ),
                  LabeledField(
                    label: 'Mention',
                    controller: _handle,
                    action: .done,
                    problem: problems?.handle,
                    note: 'People mention the group with @ and this.',
                    onChanged: (_) => setState(() => _handleWritten = true),
                  ),
                  if (_tried && _chosen.isEmpty) const Problem('Pick at least one person.'),
                ],
              ),
            ),
          ),
          SliverToBoxAdapter(
            child: SearchBox(
              'Search people',
              onChanged: (text) {
                setState(() => _filter = text.toLowerCase());
                findPeople(text);
              },
            ),
          ),
          SliverList.builder(
            itemCount: people.length,
            itemBuilder: (context, index) => PersonTile(
              people[index],
              chosen: _chosen.contains(people[index].id),
              onTap: () => setState(() {
                final id = people[index].id;
                if (!_chosen.remove(id)) _chosen.add(id);
              }),
            ),
          ),
          const SliverPadding(padding: .only(bottom: 16)),
        ],
      ),
    );
  }
}
