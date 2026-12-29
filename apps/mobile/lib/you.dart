import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'about.dart';
import 'core.dart';
import 'dates.dart';
import 'details.dart';
import 'display.dart';
import 'emoji.dart';
import 'files.dart';
import 'form.dart';
import 'my_notify.dart';
import 'own_emoji.dart';
import 'parts.dart';
import 'servers.dart';
import 'sign_in.dart';
import 'security.dart';
import 'src/rust/api/details.dart' show loadOwnDetails, setOwnDetails;
import 'src/rust/api/rows.dart';
import 'theme.dart';
import 'src/rust/api/you.dart' as rust;

/// The signed-in user, how others see them, and the app's settings.
class const YouTab({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final text = TextTheme.of(context);
    void open(Widget screen) =>
        Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));
    return Screen(
      appBar: AppBar(title: Text('You', style: text.headlineMedium)),
      body: switch (core.me) {
        null => null,
        final me => ListView(
          padding: rowsPadding(context),
          children: [
            MergeSemantics(
              child: InkWell(
                onTap: () => open(ProfileScreen(me)),
                child: Padding(
                  padding: const .fromLTRB(16, 8, 16, 16),
                  child: Row(
                    spacing: 16,
                    children: [
                      PresenceAvatar(userId: me.id, name: me.name, presence: me.presence, size: 56),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: .start,
                          children: [
                            Text(me.name, style: text.titleLarge),
                            Text(
                              '@${me.username}',
                              style: text.bodyMedium!.copyWith(
                                color: ColorScheme.of(context).onSurfaceVariant,
                              ),
                            ),
                          ],
                        ),
                      ),
                      Icon(
                        LucideIcons.chevronRight,
                        size: 16,
                        color: ColorScheme.of(context).onSurfaceVariant,
                      ),
                    ],
                  ),
                ),
              ),
            ),
            const Divider(),
            if (me.hasStatuses) _StatusRow(me.status, onTap: () => open(StatusScreen(me.status))),
            SettingRow(
              LucideIcons.circleDot,
              'Availability',
              value: presenceWord(me.presence),
              onTap: () => _pickPresence(context, me.presence),
            ),
            const Divider(),
            SettingRow(
              LucideIcons.userRoundPen,
              'Edit profile',
              onTap: () => open(ProfileScreen(me)),
            ),
            // The demo has no server to keep these.
            if (core.accounts.current != null) ...[
              SettingRow(
                LucideIcons.bell,
                'Notifications',
                onTap: () => open(const MyNotifyScreen()),
              ),
              SettingRow(
                LucideIcons.slidersHorizontal,
                'Display',
                onTap: () => open(const DisplayScreen()),
              ),
              if (me.hasOwnEmoji)
                SettingRow(
                  LucideIcons.smile,
                  'Custom emoji',
                  onTap: () => open(const OwnEmojiScreen()),
                ),
              SettingRow(
                LucideIcons.shieldCheck,
                'Security',
                onTap: () => open(const SecurityScreen()),
              ),
            ],
            ValueListenableBuilder(
              valueListenable: core.appearance,
              builder: (context, appearance, _) => SettingRow(
                LucideIcons.sunMoon,
                'Appearance',
                value: _appearances.firstWhere((choice) => choice.$1 == appearance).$2,
                onTap: () => _pickAppearance(context, appearance),
              ),
            ),
            if (core.accounts.current != null)
              SettingRow(LucideIcons.hardDrive, 'Storage', onTap: () => _showStorage(context)),
            const Divider(),
            SettingRow(
              LucideIcons.server,
              'Servers',
              // The demo has no real server, nor others to switch to.
              value: core.accounts.current?.name ?? 'Demo',
              onTap: core.accounts.current == null ? null : () => open(const ServersScreen()),
            ),
            SettingRow(LucideIcons.info, 'About Matty', onTap: () => open(const AboutScreen())),
            const SignOutRow(),
          ],
        ),
      },
    );
  }
}

const _appearances = [
  (ThemeMode.system, 'Same as phone'),
  (ThemeMode.light, 'Light'),
  (ThemeMode.dark, 'Dark'),
];

Future<void> _pickAppearance(BuildContext context, ThemeMode now) async {
  final core = Core.read(context);
  final mode = await pickOne(context, title: 'Appearance', choices: _appearances, chosen: now);
  if (mode != null) core.setAppearance(mode);
}

Future<void> _pickPresence(BuildContext context, Presence? now) async {
  final presence = await pickOne(
    context,
    title: 'Availability',
    choices: [
      for (final presence in Presence.values)
        // The automatic reply in the user's notifications turns that on.
        if (presence != .out) (presence, presenceWord(presence)!),
    ],
    chosen: now,
    leading: PresenceDot.new,
  );
  if (presence == null || !context.mounted) return;
  if (presence != .busy) return rust.setPresence(presence: presence);
  final today = DateTime.now();
  Duration? after(int minutes) => Duration(minutes: minutes);
  final length = await pickOne(
    context,
    title: 'Do not disturb',
    choices: [
      (Duration.zero, 'Until I turn it off'),
      (after(30), 'For 30 minutes'),
      (after(60), 'For 1 hour'),
      (after(120), 'For 2 hours'),
      (DateTime(today.year, today.month, today.day + 1, 9).difference(today), 'Until tomorrow'),
    ],
  );
  if (length == null) return;
  await rust.setPresence(
    presence: presence,
    busyUntil: length == .zero ? null : DateTime.now().add(length).millisecondsSinceEpoch,
  );
}

/// Shows how much the phone keeps of the open account, and deletes it.
Future<void> _showStorage(BuildContext context) async {
  final core = Core.read(context);
  final account = core.account;
  final used = await rust.storageUsed();
  if (!context.mounted) return;
  await showActions(
    context,
    'Storage',
    const [],
    about: used == 0
        ? 'No pictures or files are stored on this phone.'
        : 'Pictures and files take ${fileSize(used)} on this phone. Once deleted, they load '
              'again when you look at them.',
    last: used == 0
        ? null
        : (
            'Delete stored files',
            () async {
              // Another account can open while this shows.
              if (core.account != account) return;
              await rust.freeStorage();
              core.forgetDownloads();
              if (!context.mounted) return;
              ScaffoldMessenger.of(context)
                ..hideCurrentSnackBar()
                ..showSnackBar(SnackBar(content: Text('${fileSize(used)} freed.')));
            },
          ),
  );
}

/// The custom status, or what sets one.
class const _StatusRow(final StatusLine? status, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final status = notEnded(this.status);
    if (status == null) return SettingRow(LucideIcons.smilePlus, 'Set a status', onTap: onTap);
    final text = TextTheme.of(context);
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    return Semantics(
      container: true,
      button: true,
      child: InkWell(
        onTap: onTap,
        child: Container(
          constraints: const BoxConstraints(minHeight: 52),
          padding: const .only(left: 16, right: 4),
          child: Row(
            spacing: 12,
            children: [
              Lead(EmojiGlyph(name: status.name, emoji: status.emoji, size: 20)),
              Expanded(
                child: Padding(
                  padding: const .symmetric(vertical: 8),
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(status.text.isEmpty ? 'Status' : status.text, style: text.bodyLarge),
                      if (status.until > 0)
                        Text(
                          'Until ${Moment(status.until).end(context)}',
                          style: text.bodyMedium!.copyWith(color: quiet),
                        ),
                    ],
                  ),
                ),
              ),
              IconButton(
                tooltip: 'Clear status',
                onPressed: rust.clearStatus,
                icon: Icon(LucideIcons.x, size: 20, color: quiet),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

const _clears = [
  (ClearAfter.never, 'Don’t clear'),
  (ClearAfter.halfHour, '30 minutes'),
  (ClearAfter.hour, '1 hour'),
  (ClearAfter.fourHours, '4 hours'),
  (ClearAfter.today, 'Today'),
  (ClearAfter.week, 'This week'),
  (ClearAfter.moment, 'Another time'),
];

/// When a status set now clears.
DateTime? _end(ClearAfter clear) {
  final now = DateTime.now();
  DateTime endOf(int day) => .new(now.year, now.month, day, 23, 59, 59);
  return switch (clear) {
    .never => null,
    .halfHour => now.add(const Duration(minutes: 30)),
    .hour => now.add(const Duration(hours: 1)),
    .fourHours => now.add(const Duration(hours: 4)),
    .today => endOf(now.day),
    .week => endOf(now.day + DateTime.sunday - now.weekday),
    // Only the status itself knows.
    .moment => null,
  };
}

/// The same ones Mattermost's own apps offer.
const _suggestions = <StatusOffer>[
  .new(name: 'calendar', emoji: '📆', text: 'In a meeting', clear: .hour),
  .new(name: 'hamburger', emoji: '🍔', text: 'Out for lunch', clear: .halfHour),
  .new(name: 'sneezing_face', emoji: '🤧', text: 'Out sick', clear: .today),
  .new(name: 'house', emoji: '🏠', text: 'Working from home', clear: .today),
  .new(name: 'palm_tree', emoji: '🌴', text: 'On a vacation', clear: .week),
];

/// Sets the user's custom status.
class const StatusScreen(final StatusLine? now, {super.key}) extends StatefulWidget {
  @override
  State<StatusScreen> createState() => _StatusScreenState();
}

class _StatusScreenState extends State<StatusScreen> with ForAccount {
  late final StatusLine? _now = notEnded(widget.now);
  late final _text = TextEditingController(text: _now?.text);

  /// The emoji's name and character.
  late (String, String) _emoji = switch (_now) {
    StatusLine(:final name, :final emoji) => (name, emoji),
    null => ('speech_balloon', '💬'),
  };

  /// The status already set ends when it did, until the user says otherwise.
  late ClearAfter _clear = switch (_now) {
    null => .today,
    StatusLine(until: 0) => .never,
    _ => .moment,
  };

  /// The moment it clears at, for [ClearAfter.moment].
  late int _until = _now?.until ?? 0;

  /// The user chose the emoji, which can do without words.
  late bool _chose = _now != null;
  bool _saving = false;

  @override
  void dispose() {
    _text.dispose();
    super.dispose();
  }

  Future<void> _pickEmoji() async {
    final choice = await pickEmoji(context);
    if (choice != null && mounted) {
      setState(() {
        _emoji = (choice.name, choice.emoji);
        _chose = true;
      });
    }
  }

  Future<void> _pickClear() async {
    const title = 'Clear after';
    final clear = await pickOne(context, title: title, choices: _clears, chosen: _clear);
    if (clear == null || !mounted) return;
    if (clear == .moment) {
      final start = _until > 0 ? DateTime.fromMillisecondsSinceEpoch(_until) : null;
      final until = await pickTime(context, title: title, start: start);
      if (until == null || !mounted) return;
      _until = until.millisecondsSinceEpoch;
    }
    setState(() => _clear = clear);
  }

  void _take(StatusOffer offer) => setState(() {
    final StatusOffer(:name, :emoji, :text, :clear) = offer;
    _emoji = (name, emoji);
    _chose = true;
    _clear = clear;
    _text.text = text;
  });

  Future<void> _save() async {
    final core = Core.read(context);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    final (name, emoji) = _emoji;
    final until = _clear == .moment ? _until : _end(_clear)?.millisecondsSinceEpoch;
    final before = core.me?.status;
    final wanted = StatusLine(name: name, emoji: emoji, text: _text.text.trim(), until: until ?? 0);
    if (wanted != before) {
      if (!mayGo('Set it again.')) return;
      setState(() => _saving = true);
      rust.setStatus(account: account, emoji: name, text: wanted.text, clear: _clear, until: until);
      final saved = await core.answered(
        () => core.me?.status != before,
        const Duration(seconds: 30),
      );
      if (!mounted) return;
      if (!saved) return setState(() => _saving = false);
    }
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    // One with an emoji only says nothing in a list.
    final before = Core.of(context).me?.recentStatuses ?? const [];
    final recent = [...before.where((offer) => offer.text.isNotEmpty).take(5)];
    final suggested = [
      for (final offer in _suggestions)
        if (recent.every((other) => other.text != offer.text)) offer,
    ];
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Set a status'),
        bottom: const BarLine(),
        actions: [
          ValueListenableBuilder(
            valueListenable: _text,
            builder: (context, value, _) => BarButton(
              'Save',
              onPressed: _saving || !_chose && value.text.trim().isEmpty ? null : _save,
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
            child: Row(
              spacing: 8,
              children: [
                IconButton.filled(
                  tooltip: 'Choose an emoji',
                  style: IconButton.styleFrom(
                    backgroundColor: ColorScheme.of(context).surfaceContainer,
                    fixedSize: const .square(44),
                    shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
                  ),
                  onPressed: _pickEmoji,
                  icon: EmojiGlyph(name: _emoji.$1, emoji: _emoji.$2, size: 24),
                ),
                Expanded(
                  child: TextField(
                    controller: _text,
                    maxLength: 100,
                    textCapitalization: .sentences,
                    textInputAction: .done,
                    decoration: const InputDecoration(
                      hintText: 'What’s your status?',
                      counterText: '',
                      contentPadding: .symmetric(horizontal: 12, vertical: fieldInset),
                      border: OutlineInputBorder(
                        borderRadius: .all(.circular(10)),
                        borderSide: .none,
                      ),
                    ),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 8),
          SettingRow(
            LucideIcons.clock,
            'Clear after',
            value: _clear == .moment
                ? 'Until ${Moment(_until).until(context)}'
                : _clears.firstWhere((choice) => choice.$1 == _clear).$2,
            onTap: _pickClear,
          ),
          for (final (title, offers) in [('Recent', recent), ('Suggestions', suggested)])
            if (offers.isNotEmpty) ...[
              const Divider(),
              ListHeading(title),
              for (final offer in offers) _OfferRow(offer, onTap: () => _take(offer)),
            ],
        ],
      ),
    );
  }
}

/// A status to set with a tap, and when it clears.
class const _OfferRow(final StatusOffer offer, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return Semantics(
      container: true,
      button: true,
      child: InkWell(
        onTap: onTap,
        child: Container(
          constraints: const BoxConstraints(minHeight: 52),
          padding: const .symmetric(horizontal: 16, vertical: 8),
          child: Row(
            spacing: 12,
            children: [
              Lead(EmojiGlyph(name: offer.name, emoji: offer.emoji, size: 20)),
              Expanded(child: Text(offer.text, style: text.bodyLarge)),
              Text(
                _clears.firstWhere((choice) => choice.$1 == offer.clear).$2,
                style: text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Changes the user's picture, name, title and what an admin added.
class const ProfileScreen(final Me me, {super.key}) extends StatefulWidget {
  @override
  State<ProfileScreen> createState() => _ProfileScreenState();
}

class _ProfileScreenState extends State<ProfileScreen> with ForAccount {
  late final Profile _before = widget.me.profile;
  late final _firstName = TextEditingController(text: _before.firstName);
  late final _lastName = TextEditingController(text: _before.lastName);
  late final _nickname = TextEditingController(text: _before.nickname);
  late final _position = TextEditingController(text: _before.position);
  late final _username = TextEditingController(text: _before.username);
  late final _email = TextEditingController(text: _before.email);

  /// The server wants it with a new email address.
  final _password = TextEditingController();
  bool _showsPassword = false;

  /// What was wrong when the user last pressed Save.
  ProfileProblems _problems = const .new();
  String? _passwordProblem;

  /// A new picture is on its way.
  bool _sending = false;
  bool _saving = false;

  /// What an admin added, once the server told.
  List<DetailField> _details = const [];

  @override
  void initState() {
    super.initState();
    if (widget.me.hasDetails) _loadDetails();
  }

  @override
  void dispose() {
    for (final field in [
      _firstName,
      _lastName,
      _nickname,
      _position,
      _username,
      _email,
      _password,
    ]) {
      field.dispose();
    }
    for (final detail in _details) {
      detail.dispose();
    }
    super.dispose();
  }

  Future<void> _loadDetails() async {
    final core = Core.read(context);
    final own = await core.answer(core.ownDetails.stream, loadOwnDetails);
    if (mounted && own != null) setState(() => _details = [...own.rows.map(DetailField.new)]);
  }

  bool get _changesEmail => _email.text.trim() != _before.email;

  Future<void> _save() async {
    final core = Core.read(context);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    final before = core.me?.profile;
    final wanted = Profile(
      username: _username.text.trim(),
      email: _email.text.trim(),
      firstName: _firstName.text.trim(),
      lastName: _lastName.text.trim(),
      nickname: _nickname.text.trim(),
      position: _position.text.trim(),
    );
    final problems = rust.profileProblems(typed: wanted);
    final needsPassword = _changesEmail && _password.text.isEmpty;
    setState(() {
      _problems = problems;
      _passwordProblem = needsPassword ? 'Enter your password.' : null;
    });
    if (problems.username != null || problems.email != null || needsPassword) return;
    if (wanted != before) {
      if (!mayGo('Change it again.')) return;
      setState(() => _saving = true);
      rust.setProfile(account: account, profile: wanted, password: _password.text);
      final waits = _changesEmail && (core.me?.verifiesEmail ?? false);
      final me = core.me;
      final saved = await core.answered(
        // An address that waits for its link does not show yet.
        () => waits ? !identical(core.me, me) : core.me?.profile != before,
        const Duration(seconds: 30),
      );
      if (!mounted) return;
      if (!saved) return setState(() => _saving = false);
      if (waits) {
        core.failures.add('Open the link sent to ${wanted.email} to finish changing your email.');
      }
    }
    final changes = [for (final detail in _details) ?detail.change];
    if (changes.isNotEmpty) {
      if (!mayGo('Change it again.')) return;
      setState(() => _saving = true);
      final saved = await core.answer(
        core.ownDetails.stream,
        () => setOwnDetails(account: account, changes: changes),
      );
      if (!mounted) return;
      if (saved == null) return setState(() => _saving = false);
    }
    Navigator.pop(context);
  }

  /// Changes the picture at once, apart from Save.
  Future<void> _changePicture(Me me) async {
    final core = Core.read(context);
    final picked = await pickPicture(
      context,
      title: 'Your picture',
      remove: 'Remove picture',
      removable: me.hasPicture,
      camera: .front,
    );
    // The picture is for the server it was picked for.
    if (picked == null || !mayGo('Change your picture again.')) return;
    final before = core.avatars[me.id];
    if (picked.bytes.isEmpty) {
      await rust.removePicture(account: account);
    } else {
      await rust.setPicture(account: account, bytes: picked.bytes, name: picked.name);
    }
    if (!mounted) return;
    setState(() => _sending = true);
    await core.answered(() => !identical(core.avatars[me.id], before), const Duration(seconds: 20));
    if (mounted) setState(() => _sending = false);
  }

  Widget _picture(Me me) {
    final colors = ColorScheme.of(context);
    return Column(
      spacing: 4,
      children: [
        Stack(
          alignment: .center,
          children: [
            Avatar(userId: me.id, name: me.name, size: 96),
            if (_sending)
              Container(
                width: 96,
                height: 96,
                alignment: .center,
                decoration: BoxDecoration(
                  color: colors.surface.withValues(alpha: .7),
                  shape: .circle,
                ),
                child: const CircularProgressIndicator(semanticsLabel: 'Changing your picture'),
              ),
          ],
        ),
        if (me.locks.picture)
          Padding(
            padding: const .only(top: 4),
            child: DefaultTextStyle.merge(textAlign: .center, child: const Note(managedElsewhere)),
          )
        else
          TextButton(
            onPressed: _sending ? null : () => _changePicture(me),
            child: const Text('Change picture'),
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final me = Core.of(context).me ?? widget.me;
    final locks = me.locks;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Edit profile'),
        bottom: const BarLine(),
        actions: [
          if (!(locks.name && locks.nickname && locks.position && locks.username && locks.email) ||
              _details.any((detail) => !detail.locked))
            BarButton('Save', onPressed: _saving ? null : _save),
        ],
      ),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: pagePadding(context),
        children: [
          Column(
            spacing: 16,
            children: [
              _picture(me),
              for (final (label, field, locked, note) in [
                // One note says it for both names.
                ('First name', _firstName, locks.name, false),
                ('Last name', _lastName, locks.name, true),
                ('Nickname', _nickname, locks.nickname, true),
                ('Job title', _position, locks.position, true),
              ])
                LabeledField(
                  label: label,
                  controller: field,
                  words: true,
                  locked: locked,
                  note: locked && note ? managedElsewhere : null,
                  action: .next,
                ),
              LabeledField(
                label: 'Username',
                controller: _username,
                locked: locks.username,
                problem: _problems.username,
                note: locks.username
                    ? managedElsewhere
                    : 'Changing it breaks the mentions of you in older messages.',
                action: .next,
              ),
              LabeledField(
                label: 'Email',
                controller: _email,
                keyboard: .emailAddress,
                locked: locks.email,
                problem: _problems.email,
                note: locks.email ? managedElsewhere : null,
                onChanged: (_) => setState(() {}),
                action: .done,
              ),
              if (_changesEmail)
                LabeledField(
                  label: 'Password',
                  controller: _password,
                  hidden: !_showsPassword,
                  autofill: const [AutofillHints.password],
                  problem: _passwordProblem,
                  note: 'To change your email.',
                  action: .done,
                  end: IconButton(
                    tooltip: _showsPassword ? 'Hide password' : 'Show password',
                    onPressed: () => setState(() => _showsPassword = !_showsPassword),
                    icon: Icon(_showsPassword ? LucideIcons.eyeOff : LucideIcons.eye, size: 20),
                  ),
                ),
              for (final detail in _details) DetailBox(detail, onChanged: () => setState(() {})),
            ],
          ),
        ],
      ),
    );
  }
}
