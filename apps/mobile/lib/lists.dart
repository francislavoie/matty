import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'activity.dart';
import 'channels.dart';
import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'details.dart';
import 'files.dart';
import 'home.dart';
import 'later.dart';
import 'notes.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/choices.dart' as choices;
import 'src/rust/api/rows.dart';
import 'src/rust/api/search.dart';
import 'src/rust/api/suggestions.dart' show Suggestion;
import 'suggestions.dart';

/// The threads the user follows.
class const ThreadsScreen({super.key}) extends StatefulWidget {
  @override
  State<ThreadsScreen> createState() => _ThreadsScreenState();
}

class _ThreadsScreenState extends State<ThreadsScreen> {
  bool _unread = false;

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final rows = [
      for (final row in core.activity)
        if (row.inThread && (!_unread || row.unread)) row,
    ];
    // All the unread ones are here, so there is no need for older ones.
    final more = _unread && rows.length >= core.unreadThreads ? null : olderThreads(core);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Threads'),
        actions: [
          if (core.unreadThreads > 0)
            const IconButton(
              tooltip: 'Mark all as read',
              onPressed: rust.readAllThreads,
              icon: Icon(LucideIcons.checkCheck, size: 24),
            ),
        ],
      ),
      body: Column(
        children: [
          Padding(
            padding: const .fromLTRB(16, 0, 16, 8),
            child: ChoiceBar(
              _unread,
              choices: const {false: 'All', true: 'Unread'},
              onChanged: (unread) => setState(() => _unread = unread),
            ),
          ),
          const Divider(),
          Expanded(
            child: rows.isEmpty && more == null
                ? core.loading
                      ? const Center(child: CircularProgressIndicator.adaptive())
                      : EmptyNote(
                          _unread
                              ? 'You have read all your threads.'
                              : 'Threads you follow will be listed here.',
                        )
                : ActivityList(rows, key: ValueKey(_unread), more: more, threads: true),
          ),
        ],
      ),
    );
  }
}

/// Opens the messages the user saved, once they are there or it takes too long.
Future<void> openSaved(BuildContext context) async {
  final core = Core.read(context);
  await openList(
    context,
    load: rust.loadSaved,
    ready: () => core.saved != null,
    builder: (_) => const SavedScreen(),
  );
}

/// Messages the user saved, still to do or done. [openSaved] opens it.
class const SavedScreen({super.key}) extends StatefulWidget {
  @override
  State<SavedScreen> createState() => _SavedScreenState();
}

class _SavedScreenState extends State<SavedScreen> with Waits {
  bool _done = false;

  Future<void> _pickDue(ActivityRow row) async {
    final core = Core.read(context);
    final account = core.account;
    final now = DateTime.now();
    DateTime day(int from) => DateTime(now.year, now.month, now.day + from);
    const none = '', another = 'another';
    final picked = await pickOne(
      context,
      title: 'Do by',
      choices: [
        (dayCode(day(0)), 'Today'),
        (dayCode(day(1)), 'Tomorrow'),
        (dayCode(day(8 - now.weekday)), 'Next Monday'),
        (dayCode(day(7)), 'In a week'),
        (another, 'Another day'),
        if (row.due != null) (none, 'No date'),
      ],
      chosen: row.due,
    );
    if (picked == null || !mounted) return;
    var due = picked;
    if (picked == another) {
      final other = await pickDay(context, title: 'Do by', from: day(0), to: day(365));
      if (other == null) return;
      due = dayCode(other);
    }
    // Another account can open while this shows.
    if (core.account == account) await choices.setDue(postId: row.postId, day: due);
  }

  Future<void> _showMenu(ActivityRow row) => showActions(context, 'Saved message', [
    (
      row.done ? LucideIcons.undo2 : LucideIcons.check,
      row.done ? 'Mark as to do' : 'Mark as done',
      () => choices.finishSaved(postId: row.postId, done: !row.done),
    ),
    (
      LucideIcons.stickyNote,
      row.note.isEmpty ? 'Add a private note' : 'Edit private note',
      () => openNote(context, .saved, row.postId, hint: 'Why you kept it, what to do next'),
    ),
    if (!row.done)
      (LucideIcons.calendar, row.due == null ? 'Do by' : 'Change the day', () => _pickDue(row)),
    (
      LucideIcons.bookmarkMinus,
      'Remove from saved',
      () => rust.setSaved(postId: row.postId, saved: false),
    ),
  ]);

  @override
  Widget build(BuildContext context) {
    final saved = Core.of(context).saved;
    final rows = [...?saved?.where((row) => row.done == _done)];
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Saved')),
      body: Column(
        children: [
          Padding(
            padding: const .fromLTRB(16, 0, 16, 8),
            child: ChoiceBar(
              _done,
              choices: const {false: 'To do', true: 'Done'},
              onChanged: (done) => setState(() => _done = done),
            ),
          ),
          const Divider(),
          Expanded(
            child: switch (rows) {
              _ when saved == null => waiting(),
              [] when _done => const EmptyNote(
                'Hold a saved message and mark it as done to move it here.',
              ),
              [] => const EmptyNote('Hold a message and choose Save to find it here later.'),
              _ => PullToCatchUp(
                ask: rust.loadSaved,
                child: ListView.separated(
                  key: ValueKey(_done),
                  physics: const AlwaysScrollableScrollPhysics(),
                  padding: rowsPadding(context),
                  itemCount: rows.length,
                  separatorBuilder: (_, _) => const Divider(),
                  itemBuilder: (context, index) =>
                      ActivityTile(rows[index], onHold: () => _showMenu(rows[index])),
                ),
              ),
            },
          ),
        ],
      ),
    );
  }
}

/// Opens a channel's pinned messages, once they are there or it takes too long.
Future<void> openPinned(BuildContext context, ChannelRow channel) async {
  final core = Core.read(context);
  await openList(
    context,
    load: () {
      core.pinned.remove(channel.id);
      rust.loadPinned(channelId: channel.id);
    },
    ready: () => core.pinned.containsKey(channel.id),
    builder: (_) => PinnedScreen(channel),
  );
}

/// Messages pinned in a channel. [openPinned] opens it.
class const PinnedScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<PinnedScreen> createState() => _PinnedScreenState();
}

class _PinnedScreenState extends State<PinnedScreen> with Waits {
  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(titleSpacing: 0, title: const Text('Pinned messages'), bottom: const BarLine()),
    body: switch (Core.of(context).pinned[widget.channel.id]) {
      null => waiting(),
      [] => const EmptyNote(
        'Hold a message and choose Pin to channel to keep it here for everyone.',
      ),
      final rows => ListView.separated(
        padding: rowsPadding(context),
        itemCount: rows.length,
        separatorBuilder: (_, _) => const Divider(),
        itemBuilder: (context, index) => ActivityTile(
          rows[index],
          onHold: () => showFoundMenu(context, rows[index], unpins: true),
        ),
      ),
    },
  );
}

/// Opens a channel's files, once they are there or it takes too long.
Future<void> openChannelFiles(BuildContext context, ChannelRow channel) async {
  final core = Core.read(context);
  await openList(
    context,
    load: () {
      core.files.remove(channel.id);
      rust.loadFiles(channelId: channel.id);
    },
    ready: () => core.files.containsKey(channel.id),
    builder: (_) => FilesScreen(channel),
  );
}

/// The newest files in a channel. [openChannelFiles] opens it.
class const FilesScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<FilesScreen> createState() => _FilesScreenState();
}

class _FilesScreenState extends State<FilesScreen> with Waits {
  String _filter = '';

  @override
  Widget build(BuildContext context) {
    final files = Core.of(context).files[widget.channel.id];
    final shown = [...?files?.where((file) => file.name.toLowerCase().contains(_filter))];
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Files')),
      body: Column(
        children: [
          SearchBox(
            'Search files',
            onChanged: (text) => setState(() => _filter = text.toLowerCase()),
          ),
          Expanded(
            child: switch (shown) {
              _ when files == null => waiting(),
              [] when _filter.isEmpty => const EmptyNote(
                'Files shared in this channel will be listed here.',
              ),
              [] => const EmptyNote('No file has that name.'),
              _ => FileList(shown),
            },
          ),
        ],
      ),
    );
  }
}

enum const _Find(final String label) {
  messages('Messages'),
  files('Files'),
}

/// Finds messages and files in the team and the user's direct ones.
class const SearchScreen(
  final String terms, {
  super.key,

  /// It searches at once. Otherwise [terms] wait for more words.
  final bool run = true,
}) extends StatefulWidget {
  @override
  State<SearchScreen> createState() => _SearchScreenState();
}

class _SearchScreenState extends State<SearchScreen> {
  late final _box = TextEditingController(text: widget.terms);
  final _focus = FocusNode();
  late final bool _runs = widget.run && widget.terms.isNotEmpty;
  late String _terms = _runs ? widget.terms : '';
  _Find _find = .messages;

  /// What the messages found are narrowed to. Null is every channel.
  String? _channel;
  bool _everywhere = false;
  final _only = <_Only>{};

  /// How many pages there were when the user asked for more, although what
  /// they are narrowed to may not be in the next one.
  int _askedAt = 0;

  static String get _today => _iso(DateTime.now());
  static String _iso(DateTime day) => day.toIso8601String().substring(0, 10);

  @override
  void initState() {
    super.initState();
    _box.addListener(_knowPeople);
    _search(_terms);
  }

  /// Asks once for everyone, to name them and to finish `from:` with.
  void _knowPeople() {
    if (_box.text.isEmpty) return;
    _box.removeListener(_knowPeople);
    needPeople(Core.read(context));
  }

  void _search(String terms) {
    _terms = terms;
    if (terms.isEmpty) return;
    _channel = null;
    Core.read(context).rememberSearch(terms);
    _again();
  }

  /// Asks for the first page.
  void _again() {
    _askedAt = 0;
    // The same words may have been looked for elsewhere.
    Core.read(context).found = null;
    rust.search(
      terms: _terms,
      utcOffset: DateTime.now().timeZoneOffset.inSeconds,
      allTeams: _everywhere,
    );
  }

  /// Puts [text] in the box, and searches for it when it is [whole].
  void _write(String text, {bool whole = false}) {
    _box.value = TextEditingValue(
      text: text,
      selection: .collapsed(offset: text.length),
    );
    if (whole) {
      _focus.unfocus();
      setState(() => _search(text.trim()));
    } else {
      _focus.requestFocus();
    }
  }

  /// What the words written name: channels and people, the best match first.
  Widget _named(MattyCore core, String written) {
    final filter = written.toLowerCase();
    final channels = core.sections
        .expand((section) => section.channels)
        .where((row) => row.kind == .public || row.kind == .private)
        .named(filter);
    final direct = core.messages.named(filter);
    final others = othersNamed(core, filter, direct);
    final channel = channels.firstOrNull?.match(filter) ?? 9;
    final person = direct.firstOrNull?.match(filter) ?? 9;
    final groups = [
      if (channels.isNotEmpty) ...[
        const ListHeading('Channels'),
        for (final row in channels.take(20)) ChannelTile(row),
      ],
      if (direct.isNotEmpty || others.isNotEmpty) ...[
        const ListHeading('People'),
        for (final row in direct.take(20)) ChannelTile(row),
        for (final row in others.take(20))
          PersonTile(row, onTap: () => messagePerson(context, row.id)),
      ],
    ];
    final split = groups.indexWhere((row) => row is ListHeading && row.text == 'People');
    return ListView(
      keyboardDismissBehavior: .onDrag,
      padding: rowsPadding(context),
      children: [
        HomeRow(
          icon: LucideIcons.search,
          label: 'Search messages for “$written”',
          onTap: () => _write(written, whole: true),
        ),
        if (person < channel && split > 0) ...[
          ...groups.skip(split),
          ...groups.take(split),
        ] else
          ...groups,
      ],
    );
  }

  /// Adds a term to what is written.
  void _add(String term) {
    final written = _box.text.trimRight();
    _write(written.isEmpty ? term : '$written $term');
  }

  @override
  void dispose() {
    _box.dispose();
    _focus.dispose();
    super.dispose();
  }

  Future<void> _pickDays(SearchDays chosen, int firstWeekday) async {
    final days = await pickOne<SearchDays>(
      context,
      title: 'Sent',
      choices: [
        for (final days in SearchDays.values)
          (days, days == .other ? 'Between two days…' : _daysName(days)),
      ],
      chosen: chosen,
    );
    if (days == null || !mounted) return;
    if (days != .other) {
      return _write(
        searchOnDays(terms: _terms, days: days, today: _today, firstWeekday: firstWeekday),
        whole: true,
      );
    }
    final first = await pickDay(context, title: 'First day');
    if (first == null || !mounted) return;
    final last = await pickDay(context, title: 'Last day', from: first);
    if (last == null || !mounted) return;
    _write(searchBetween(terms: _terms, first: _iso(first), last: _iso(last)), whole: true);
  }

  static String _daysName(SearchDays days) => switch (days) {
    .any => 'Any time',
    .today => 'Today',
    .week => 'This week',
    .month => 'This month',
    .other => 'Chosen days',
  };

  Future<void> _pickTeams() async {
    final everywhere = await pickOne(
      context,
      title: 'Search in',
      choices: const [(false, 'This team'), (true, 'All teams')],
      chosen: _everywhere,
    );
    if (everywhere == null || everywhere == _everywhere || !mounted) return;
    setState(() {
      _everywhere = everywhere;
      _channel = null;
      _again();
    });
  }

  /// Offers the channels the messages found are in, those with most first.
  Future<void> _pickChannel(List<ActivityRow> rows) async {
    final counts = <String, int>{};
    for (final ActivityRow(:channel) in rows) {
      counts.update(channel.id, (count) => count + 1, ifAbsent: () => 1);
    }
    final names = {for (final row in rows) row.channel.id: listedName(row.channel)};
    final channels = names.keys.toList()..sort((a, b) => counts[b]!.compareTo(counts[a]!));
    final picked = await pickOne<(String?,)>(
      context,
      title: 'Channel',
      choices: [
        ((null,), 'All channels'),
        for (final id in channels) ((id,), '${names[id]} (${counts[id]})'),
      ],
      chosen: (_channel,),
    );
    if (picked != null && mounted) setState(() => _channel = picked.$1);
  }

  Future<void> _pickOnly() => openSheet(
    context,
    (_) => StatefulBuilder(
      builder: (context, redraw) => SheetRows([
        const SheetTitle('Filters'),
        for (final only in _Only.values)
          SwitchRow(
            only.label,
            about: only.about,
            value: _only.contains(only),
            onChanged: (on) {
              setState(() => on ? _only.add(only) : _only.remove(only));
              redraw(() {});
            },
          ),
      ]),
    ),
  );

  /// The rows left of those found.
  List<ActivityRow> _narrow(List<ActivityRow> rows) {
    final threads = <String>{};
    final left = [
      for (final row in rows)
        if ((_channel == null || row.channel.id == _channel) &&
            _only.every((only) => only.keeps(row)) &&
            (!_only.contains(_Only.threads) ||
                threads.add(row.rootId.isEmpty ? row.postId : row.rootId)))
          row,
    ];
    return _only.contains(_Only.oldest) ? (left..sort((a, b) => a.at.compareTo(b.at))) : left;
  }

  static const _waiting = Center(child: CircularProgressIndicator.adaptive());

  Widget _messages(CoreEvent_Found found) {
    final CoreEvent_Found(:rows, :pages, :more, :moreFailed) = found;
    final shown = _narrow(rows);
    final narrowed = _channel != null || _only.isNotEmpty;
    if (shown.isEmpty && found.reach == .phoneFirst) return _waiting;
    if (rows.isEmpty) return EmptyNote('No message has “$_terms” in it.');
    if (shown.isEmpty && !more) return const EmptyNote('No messages match.');
    return ListView.separated(
      key: ValueKey(_terms),
      keyboardDismissBehavior: .onDrag,
      padding: rowsPadding(context),
      itemCount: shown.length + (more ? 1 : 0),
      separatorBuilder: (_, _) => const Divider(),
      itemBuilder: (context, index) {
        if (index < shown.length) {
          final row = shown[index];
          return ActivityTile(row, onHold: () => showFoundMenu(context, row));
        }
        // Few of the next ones may match, so they come one page at a time.
        if (narrowed && _askedAt != pages && !moreFailed) {
          return ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 60),
            child: Center(
              child: TextButton(
                onPressed: () => setState(() => _askedAt = pages),
                child: const Text('Look through older messages'),
              ),
            ),
          );
        }
        return MoreRow(key: ValueKey(pages), failed: moreFailed, onMore: rust.searchMore);
      },
    );
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final found = switch (core.found) {
      final found? when found.terms == _terms => found,
      _ => null,
    };
    final rows = found?.rows ?? const [];
    final firstWeekday = MaterialLocalizations.of(context).firstDayOfWeekIndex;
    final days = searchDays(terms: _terms, today: _today, firstWeekday: firstWeekday);
    final narrows = [
      Narrow(_daysName(days), onPressed: () => _pickDays(days, firstWeekday)),
      if (core.teams.length > 1)
        Narrow(_everywhere ? 'All teams' : 'This team', onPressed: _pickTeams),
    ];
    final channel = rows.where((row) => row.channel.id == _channel).firstOrNull?.channel;
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Search')),
      body: Column(
        children: [
          SearchBox(
            'Search',
            controller: _box,
            focusNode: _focus,
            autofocus: !_runs,
            onChanged: (terms) {
              if (terms.isEmpty && _terms.isNotEmpty) setState(() => _terms = '');
              if (!terms.contains(':')) findPeople(terms.trim());
            },
            onSearch: (terms) => setState(() => _search(terms)),
          ),
          Expanded(
            child: ValueListenableBuilder(
              valueListenable: _box,
              builder: (context, written, results) {
                final suggested = written.text == _terms
                    ? const <Suggestion>[]
                    : searchSuggestions(terms: written.text, today: _today);
                if (suggested.isNotEmpty) {
                  return ListView.builder(
                    padding: .zero,
                    itemExtent: choiceHeight(context),
                    itemCount: suggested.length,
                    itemBuilder: (_, index) =>
                        SuggestionRow(suggested[index], onPick: (row) => _write(row.value)),
                  );
                }
                final words = written.text.trim();
                if (words.isNotEmpty && words != _terms && !words.contains(':')) {
                  return _named(core, words);
                }
                return results!;
              },
              child: _terms.isEmpty
                  ? _SearchHelp(onWrite: _add, onSearch: (terms) => _write(terms, whole: true))
                  : Column(
                      crossAxisAlignment: .stretch,
                      children: [
                        Padding(
                          padding: const .fromLTRB(16, 0, 16, 8),
                          child: ChoiceBar(
                            _find,
                            choices: {for (final find in _Find.values) find: find.label},
                            onChanged: (find) => setState(() => _find = find),
                          ),
                        ),
                        const Divider(),
                        if (_find == .messages || found == null)
                          NarrowBar([
                            if (_find == .messages)
                              Narrow(
                                _only.isEmpty ? 'Filters' : 'Filters (${_only.length})',
                                onPressed: _pickOnly,
                              ),
                            ...narrows,
                            if (_find == .messages)
                              Narrow(
                                channel == null ? 'All channels' : listedName(channel),
                                onPressed: () => _pickChannel(rows),
                              ),
                          ]),
                        // Over the list, so nothing moves once the server answers.
                        SizedBox(
                          height: 0,
                          child: found?.reach == .phoneFirst
                              ? const OverflowBox(
                                  alignment: .topCenter,
                                  maxHeight: 2,
                                  child: LinearProgressIndicator(
                                    minHeight: 2,
                                    backgroundColor: Colors.transparent,
                                    semanticsLabel: 'Searching the server',
                                  ),
                                )
                              : null,
                        ),
                        Expanded(
                          child: switch (found) {
                            null => _waiting,
                            CoreEvent_Found(:final problem?) => EmptyNote(problem),
                            CoreEvent_Found(reach: .phoneFirst) when _find == .files => _waiting,
                            CoreEvent_Found(reach: .phone) when _find == .files => const EmptyNote(
                              'Files can only be searched on the server.',
                            ),
                            CoreEvent_Found(:final files) when _find == .files => FileList(
                              files,
                              key: ValueKey(_terms),
                              withChannel: true,
                              narrowed: narrows,
                              none: 'No file has “$_terms” in it.',
                            ),
                            final found => _messages(found),
                          },
                        ),
                        if (found case CoreEvent_Found(reach: .phone, problem: null))
                          const _PhoneOnly(),
                      ],
                    ),
            ),
          ),
        ],
      ),
    );
  }
}

/// Under what was found when the server did not answer.
class const _PhoneOnly() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return Semantics(
      liveRegion: true,
      child: ColoredBox(
        color: colors.surfaceContainer,
        child: SafeArea(
          top: false,
          child: Padding(
            padding: const .symmetric(horizontal: 16, vertical: 8),
            child: Text(
              'These are from this phone. The server may have more.',
              textAlign: .center,
              style: TextTheme.of(context).bodySmall!.copyWith(color: colors.onSurfaceVariant),
            ),
          ),
        ),
      ),
    );
  }
}

/// Which of the messages found to show, and how.
enum const _Only(final String label, [final String about = '']) {
  files('With files'),
  links('With links'),
  people('Written by people', 'Without bots and integrations.'),
  loud('Without muted channels'),
  threads('One for each thread'),
  oldest('Oldest first', 'Of the messages loaded so far.');

  bool keeps(ActivityRow row) => switch (this) {
    files => row.hasFiles,
    links => row.hasLinks,
    people => !row.bot,
    loud => !row.channel.muted,
    threads || oldest => true,
  };
}

/// What the user searched for before, which [onSearch] runs again, and what a
/// search can say, which [onWrite] adds to the box.
class const _SearchHelp({
  required final ValueChanged<String> onWrite,
  required final ValueChanged<String> onSearch,
}) extends StatelessWidget {
  /// Runs a search again. The pin at its end keeps it or lets it go.
  Widget _again(MattyCore core, String terms, {required bool pinned, bool canPin = true}) =>
      ListTile(
        minTileHeight: 52,
        contentPadding: const .only(left: 16, right: 4),
        leading: Icon(pinned ? LucideIcons.pin : LucideIcons.history, size: 20),
        title: Text(terms, maxLines: 2, overflow: .ellipsis),
        trailing: canPin
            ? IconButton(
                tooltip: pinned ? 'Unpin “$terms”' : 'Pin “$terms”',
                onPressed: () => core.pinSearch(terms, pin: !pinned),
                icon: Icon(pinned ? LucideIcons.pinOff : LucideIcons.pin, size: 20),
              )
            : null,
        onTap: () => onSearch(terms),
      );

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final text = TextTheme.of(context);
    final account = core.accounts.current;
    final searches = account?.searches ?? const [];
    final pinned = account?.pinned ?? const [];
    final today = DateTime.now().toIso8601String().substring(0, 10);
    final rows = {
      for (final row in core.sections.expand((section) => section.channels)) row.id: row,
      for (final row in core.messages) row.id: row,
    };
    final recent = core.recent.map((id) => rows[id]).nonNulls.take(5);
    return ListView(
      keyboardDismissBehavior: .onDrag,
      padding: rowsPadding(context),
      children: [
        if (recent.isNotEmpty) ...[
          const ListHeading('Recent'),
          for (final row in recent) ChannelTile(row),
        ],
        if (pinned.isNotEmpty) ...[
          const ListHeading('Pinned searches'),
          for (final terms in pinned) _again(core, terms, pinned: true),
          const Divider(),
        ],
        if (searches.isNotEmpty) ...[
          ListHeading(
            'Recent searches',
            end: TextButton(onPressed: core.clearSearches, child: const Text('Clear')),
          ),
          for (final terms in searches)
            _again(
              core,
              terms,
              pinned: false,
              // A full list takes no more.
              canPin: pinned.length < MattyCore.mostPinned,
            ),
          const Divider(),
        ],
        const ListHeading('Narrow a search'),
        for (final (write, example, about) in [
          ('from:', 'from:ada', 'Sent by someone, by their username'),
          ('in:', 'in:design', 'Sent in one channel'),
          ('on:', 'on:$today', 'Sent on one day'),
          ('before:', 'before:$today', 'Sent before a day'),
          ('after:', 'after:$today', 'Sent after a day'),
          ('"', '"release notes"', 'With exactly these words'),
          ('-', '-lunch', 'Without a word'),
        ])
          ListTile(
            minTileHeight: 60,
            title: Text(example, style: text.bodyLarge),
            subtitle: Text(about),
            onTap: () => onWrite(write),
          ),
      ],
    );
  }
}

/// Messages the user began and has not sent, and those the server sends later.
/// It opens at those when [scheduled] is set.
class const DraftsScreen({super.key, final bool scheduled = false}) extends StatefulWidget {
  @override
  State<DraftsScreen> createState() => _DraftsScreenState();
}

class _DraftsScreenState extends State<DraftsScreen> {
  late bool _scheduled = widget.scheduled;

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final waiting = core.scheduled.length;
    final both = waiting > 0 || (core.me?.canSchedule ?? false);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Drafts'),
        bottom: both ? null : const BarLine(),
      ),
      body: Column(
        children: [
          if (both) ...[
            Padding(
              padding: const .fromLTRB(16, 0, 16, 8),
              child: ChoiceBar(
                _scheduled,
                choices: {
                  false: 'Drafts',
                  true: waiting == 0 ? 'Scheduled' : 'Scheduled ($waiting)',
                },
                onChanged: (scheduled) => setState(() => _scheduled = scheduled),
              ),
            ),
            const Divider(),
          ],
          Expanded(child: both && _scheduled ? const ScheduledList() : const _Drafts()),
        ],
      ),
    );
  }
}

class const _Drafts() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = Core.of(context).drafts;
    if (rows.isEmpty) {
      return const EmptyNote('No drafts.');
    }
    return ListView.separated(
      padding: rowsPadding(context),
      itemCount: rows.length,
      separatorBuilder: (_, _) => const Divider(),
      itemBuilder: (context, index) {
        final DraftRow(:channel, :rootId, :text, :files, :at) = rows[index];
        return UnsentTile(
          place: rootId.isEmpty ? channel.name : 'Thread in ${channel.name}',
          at: Moment(at).short(context),
          text: text,
          files: files,
          onTap: () => openConversation(context, channel, rootId: rootId),
          onLongPress: () => _showDraftActions(context, rows[index]),
        );
      },
    );
  }
}

/// What can be done with a message the user began, as in Mattermost.
Future<void> _showDraftActions(BuildContext context, DraftRow row) {
  final screen = lasting(context);
  // Another account can open before the user is done.
  final core = Core.read(screen);
  final account = core.account;
  return showActions(
    screen,
    'Draft',
    [
      (LucideIcons.pencil, 'Edit', () => openConversation(screen, row.channel, rootId: row.rootId)),
      if (row.text.trim().isNotEmpty) copyAction(screen, 'Text', row.text),
    ],
    last: (
      'Delete',
      () async {
        final sure = await confirm(
          screen,
          title: 'Delete draft?',
          text: 'What you wrote will be gone.',
          action: 'Delete',
        );
        if (!sure || !core.goesTo(account, 'Delete it again.')) return;
        rust.saveDraft(
          account: account,
          channelId: row.channel.id,
          rootId: row.rootId,
          text: '',
          fileIds: const [],
        );
      },
    ),
  );
}

/// A message that is not sent yet: where it goes, what it says and what goes
/// with it, with a [note] below.
class const UnsentTile({
  super.key,
  required final String place,
  final String? at,
  required final String text,
  required final List<DraftFile> files,

  /// How it is marked.
  final Widget? marks,
  final Widget? note,
  required final VoidCallback onTap,
  final VoidCallback? onLongPress,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final style = TextTheme.of(context);
    final quiet = style.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    return InkWell(
      onTap: onTap,
      onLongPress: onLongPress,
      child: Padding(
        padding: const .symmetric(horizontal: 16, vertical: 12),
        child: Column(
          crossAxisAlignment: .start,
          children: [
            Row(
              spacing: 8,
              children: [
                Expanded(
                  child: Text(place, overflow: .ellipsis, style: style.labelLarge),
                ),
                if (at case final at?) Text(at, style: quiet),
              ],
            ),
            if (text.trim().isNotEmpty)
              Text(text, maxLines: 3, overflow: .ellipsis, style: style.bodyLarge),
            if (files.isNotEmpty)
              Row(
                spacing: 8,
                children: [
                  Icon(LucideIcons.paperclip, size: 16, color: quiet.color),
                  Expanded(
                    child: Text(
                      files.map((file) => file.name).join(', '),
                      overflow: .ellipsis,
                      style: quiet,
                    ),
                  ),
                ],
              ),
            ?marks,
            ?note,
          ],
        ),
      ),
    );
  }
}

/// Who someone is and what can be done with them. [onMention] writes their name
/// in the conversation they were opened from. [onAdmin] makes them an admin
/// of the channel or team they are listed in, or no longer one.
Future<void> showPerson(
  BuildContext context,
  PersonRow person, {
  VoidCallback? onMention,
  VoidCallback? onAdmin,
  VoidCallback? onRemove,
  String place = 'channel',
}) {
  context = lasting(context);
  final hidden = rust.hidesPerson(userId: person.id);
  final note = choices.noteOn(what: .person, id: person.id);
  return showSheet(
    context,
    (sheet, close) => [
      PersonHead(person),
      Padding(
        padding: const .all(16),
        child: Row(
          spacing: 8,
          children: [
            Expanded(
              child: FilledButton.icon(
                onPressed: () => close(() => messagePerson(context, person.id)),
                icon: const Icon(LucideIcons.messageCircle, size: 20),
                label: const Text('Message'),
              ),
            ),
            if (onMention != null)
              Expanded(
                child: OutlinedButton.icon(
                  onPressed: () => close(onMention),
                  icon: const Icon(LucideIcons.atSign, size: 20),
                  label: const Text('Mention'),
                ),
              ),
          ],
        ),
      ),
      if (note.isNotEmpty)
        Padding(
          padding: const .fromLTRB(16, 0, 16, 16),
          child: Row(
            crossAxisAlignment: .start,
            spacing: 8,
            children: [
              LineIcon(
                LucideIcons.stickyNote,
                style: TextTheme.of(sheet).bodyMedium!,
                color: ColorScheme.of(sheet).onSurfaceVariant,
                label: 'Private note',
              ),
              Expanded(child: Text(note)),
            ],
          ),
        ),
      if (person.id != Core.read(context).me?.id) const Divider(),
      if (Core.read(context).me?.hasDetails ?? false)
        SheetAction(
          LucideIcons.idCard,
          'Profile details',
          onTap: () => close(
            () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => DetailsScreen(person)),
            ),
          ),
        ),
      if (person.id != Core.read(context).me?.id) ...[
        SheetAction(
          LucideIcons.stickyNote,
          note.isEmpty ? 'Add a private note' : 'Edit private note',
          onTap: () => close(
            () => openNote(context, .person, person.id, hint: 'Where you met, what they work on'),
          ),
        ),
        SheetAction(
          hidden ? LucideIcons.eye : LucideIcons.eyeOff,
          hidden ? 'Show their messages' : 'Hide their messages',
          onTap: () => close(() => rust.hidePerson(userId: person.id, hidden: !hidden)),
        ),
      ],
      if (onAdmin != null)
        SheetAction(
          person.admin ? LucideIcons.shieldOff : LucideIcons.shield,
          person.admin ? 'Remove as $place admin' : 'Make $place admin',
          onTap: () => close(onAdmin),
        ),
      if (onRemove != null)
        SheetAction(
          LucideIcons.userMinus,
          'Remove from $place',
          danger: true,
          onTap: () => close(onRemove),
        ),
    ],
  );
}

/// The direct message with someone, which the server may have to make. Null
/// when it does not.
Future<ChannelRow?> directWith(BuildContext context, String userId) async {
  final core = Core.read(context);
  var channel = rust.messagePerson(userId: userId);
  if (channel == null) {
    final opened = core.opened.stream.listen((row) {
      if (row.userId == userId) channel = row;
      core.look();
    });
    await core.until(() => channel != null, const Duration(seconds: 10));
    await opened.cancel();
  }
  return channel;
}

/// Opens the direct message with someone.
Future<void> messagePerson(BuildContext context, String userId, {bool replace = false}) async {
  final channel = await directWith(context, userId);
  if (channel != null && context.mounted) {
    await openConversation(context, channel, replace: replace);
  }
}

/// Has [MattyCore.people] filled, for a search that also finds people the user
/// has no messages with.
void needPeople(MattyCore core) {
  if (core.people == null) rust.loadPeople();
}

/// Has [MattyCore.people] take in those that [name] names, on a server with more
/// people than it lists.
void findPeople(String name) => rust.findPeople(term: name);

/// Everyone [filter] names whose direct message is not in [shown].
List<PersonRow> othersNamed(MattyCore core, String filter, List<ChannelRow> shown) {
  if (filter.isEmpty) return const [];
  final listed = {for (final row in shown) row.userId};
  return core.people?.where((person) => !listed.contains(person.id)).named(filter) ?? const [];
}

/// Picks who to write to.
///
/// It starts with [chosen], whom the new group is to have too.
class const NewMessageScreen({super.key, final Set<String> chosen = const {}})
    extends StatefulWidget {
  @override
  State<NewMessageScreen> createState() => _NewMessageScreenState();
}

class _NewMessageScreenState extends State<NewMessageScreen> with Waits {
  String _filter = '';

  /// Who it goes to: one person, or a group.
  late final _chosen = {...widget.chosen};
  final _search = TextEditingController();
  bool _opening = false;

  /// Mattermost has groups of up to eight, with the user.
  static const _most = 7;

  void _choose(String id) {
    if (_opening) return;
    if (!_chosen.contains(id) && _chosen.length == _most) {
      ScaffoldMessenger.of(context)
        ..removeCurrentSnackBar()
        ..showSnackBar(
          const SnackBar(content: Text('A group has up to 8 people. Create a channel for more.')),
        );
      return;
    }
    setState(() {
      if (!_chosen.remove(id)) _chosen.add(id);
      // The next name is typed into an empty box.
      _search.clear();
      _filter = '';
    });
  }

  Future<void> _open() async {
    if (_chosen.length == 1) return messagePerson(context, _chosen.first, replace: true);
    final core = Core.read(context);
    setState(() => _opening = true);
    final asked = {..._chosen};
    // An earlier one can come late, with other people in it.
    final opened = await core.answer(
      core.grouped.stream.where((event) => setEquals({...event.people}, asked)),
      () => unawaited(rust.messageGroup(userIds: [...asked])),
    );
    if (!mounted) return;
    setState(() => _opening = false);
    if (opened != null) await openConversation(context, opened.channel, replace: true);
  }

  @override
  void initState() {
    super.initState();
    rust.loadPeople();
  }

  @override
  void dispose() {
    _search.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final all = Core.of(context).people;
    final people = all?.named(_filter) ?? const <PersonRow>[];
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('New message'),
        actions: [BarButton('Start', onPressed: _opening || _chosen.isEmpty ? null : _open)],
      ),
      body: Column(
        children: [
          SearchBox(
            'Search people',
            controller: _search,
            autofocus: true,
            onChanged: (text) {
              setState(() => _filter = text.toLowerCase());
              findPeople(text);
            },
          ),
          if (_chosen.isNotEmpty)
            SizedBox(
              height: 44,
              child: ListView(
                scrollDirection: .horizontal,
                padding: const .symmetric(horizontal: 16),
                children: [
                  for (final person in all ?? const <PersonRow>[])
                    if (_chosen.contains(person.id))
                      Padding(
                        padding: const .only(right: 8),
                        child: InputChip(
                          materialTapTargetSize: .shrinkWrap,
                          label: Text(person.name),
                          deleteIcon: const Icon(LucideIcons.x, size: 20),
                          onDeleted: () => _choose(person.id),
                          deleteButtonTooltipMessage: 'Remove ${person.name}',
                        ),
                      ),
                ],
              ),
            ),
          Expanded(
            child: all == null
                ? waiting()
                : people.isEmpty && _filter.isNotEmpty
                ? const EmptyNote('Nobody has that name.')
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    padding: rowsPadding(context),
                    itemCount: people.length,
                    itemBuilder: (context, index) {
                      final id = people[index].id;
                      return PersonTile(
                        people[index],
                        onTap: () => _choose(id),
                        end: Padding(
                          padding: const .all(12),
                          child: _chosen.contains(id)
                              ? Icon(
                                  LucideIcons.circleCheck,
                                  size: 24,
                                  color: ColorScheme.of(context).primary,
                                  semanticLabel: 'Chosen',
                                )
                              : Icon(
                                  LucideIcons.circle,
                                  size: 24,
                                  color: ColorScheme.of(context).outline,
                                ),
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
