import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'channel_notify.dart';
import 'channels.dart';
import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'lists.dart';
import 'notifications.dart';
import 'src/rust/api/choices.dart' as choices;
import 'src/rust/api/rows.dart';
import 'src/rust/api/you.dart' as rust;

/// What the phone said last about letting Matty notify.
bool _knownRefused = false;

/// Opens the user's notification settings once the phone has said whether it
/// lets Matty notify at all, so that the note about it is there from the start.
Future<void> openMyNotify(BuildContext context) async {
  if (defaultTargetPlatform case .iOS || .android) {
    try {
      _knownRefused = await notificationsRefused().timeout(const Duration(milliseconds: 250));
    } on Exception {
      // As last known.
    }
  }
  if (!context.mounted) return;
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => const MyNotifyScreen()));
}

/// What keeps notifications from this phone, and what to do about it.
class const _Reach() extends StatefulWidget {
  @override
  State<_Reach> createState() => _ReachState();
}

class _ReachState extends State<_Reach> {
  static final _guide = Uri.parse(
    'https://github.com/karyalabs/matty/blob/master/docs/notifications.md',
  );
  late final AppLifecycleListener _lifecycle;
  bool _refused = _knownRefused;

  @override
  void initState() {
    super.initState();
    // The user may have changed it in Settings meanwhile.
    _lifecycle = AppLifecycleListener(onShow: _look);
    _look();
  }

  @override
  void dispose() {
    _lifecycle.dispose();
    super.dispose();
  }

  Future<void> _look() async {
    if (defaultTargetPlatform case != .iOS && != .android) return;
    final refused = _knownRefused = await notificationsRefused();
    if (mounted && refused != _refused) setState(() => _refused = refused);
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final android = defaultTargetPlatform == .android;
    final cannot = android || core.canNotify[core.accounts.open] == false;
    if (!_refused && !cannot) return const SizedBox.shrink();
    return Column(
      crossAxisAlignment: .start,
      children: [
        Padding(
          padding: const .fromLTRB(16, 16, 16, 4),
          child: Note(
            _refused
                ? 'Notifications are off for Matty on this phone.'
                : android
                ? 'Matty can only notify you while it runs. Android closes it some '
                      'time after you leave it.'
                : 'Your server can only notify you here while Matty is open. For '
                      'the rest, its admin has to add Matty’s notifications plugin.',
          ),
        ),
        if (_refused)
          const SettingRow(
            LucideIcons.settings,
            'Turn them on in Settings',
            onTap: openNotificationSettings,
          )
        else if (!android)
          SettingRow(
            LucideIcons.externalLink,
            'How to add the plugin',
            onTap: () => launchUrl(_guide, mode: .externalApplication),
          ),
        const Divider(),
      ],
    );
  }
}

/// What notifies the user, everywhere but where a channel says otherwise.
class const MyNotifyScreen({super.key}) extends StatefulWidget {
  @override
  State<MyNotifyScreen> createState() => _MyNotifyScreenState();
}

class _MyNotifyScreenState extends State<MyNotifyScreen> {
  final _word = TextEditingController();

  /// As last known: when the session ends, this is still there to slide away.
  late Me _me;

  @override
  void dispose() {
    _word.dispose();
    super.dispose();
  }

  Future<void> _add() async {
    final typed = _word.text;
    if (typed.trim().isEmpty) return;
    final core = Core.read(context);
    final before = core.me?.notify.keywords;
    unawaited(rust.changeMyNotify(change: .addKeywords(typed)));
    _word.clear();
    final refused = await core.refused(
      () => !mounted || !listEquals(core.me?.notify.keywords, before),
      const Duration(seconds: 30),
    );
    // What the server did not take is there to try again.
    if (refused && mounted && _word.text.isEmpty) _word.text = typed;
  }

  @override
  Widget build(BuildContext context) {
    final me = _me = Core.of(context).me ?? _me;
    final notify = me.notify;
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Notifications'), bottom: const BarLine()),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: rowsPadding(context),
        children: [
          const _Reach(),
          if (notify.toPhones) ...[
            const ListHeading('On my phone'),
            Kept(
              value: notify.level,
              onChanged: (level) => rust.changeMyNotify(change: .level(level)),
              builder: (level, change) => SettingRow(
                LucideIcons.bell,
                'Notify me about',
                value: notifyName(level),
                onTap: () async {
                  final picked = await pickOne(
                    context,
                    title: 'Notify me about',
                    choices: [for (final level in NotifyLevel.values) (level, notifyName(level))],
                    chosen: level,
                  );
                  if (picked != null) change(picked);
                },
              ),
            ),
            Kept(
              value: notify.when,
              onChanged: (when) => rust.changeMyNotify(change: .when(when)),
              builder: (when, change) => SettingRow(
                LucideIcons.clock,
                'When to notify me',
                value: _whenName(when),
                onTap: () async {
                  final picked = await pickOne(
                    context,
                    title: 'When to notify me',
                    choices: [for (final when in NotifyWhen.values) (when, _whenName(when))],
                    chosen: when,
                  );
                  if (picked != null) change(picked);
                },
              ),
            ),
            // Without threads, a reply is a message like any other.
            if (me.display.threads)
              Setting(
                icon: LucideIcons.messagesSquare,
                title: 'Replies in threads I follow',
                about: 'Every reply, not only mentions.',
                value: notify.replies,
                onChanged: (on) => rust.changeMyNotify(change: .replies(on)),
              ),
          ] else
            const Padding(
              padding: .all(16),
              child: Note('Your server does not send notifications to phones.'),
            ),
          if (notify.email case final email?) ...[
            const Divider(),
            const ListHeading('By email'),
            Setting(
              icon: LucideIcons.mail,
              title: 'Email me',
              about: 'Mentions and direct messages, when you are away or offline.',
              value: email,
              onChanged: (on) => rust.changeMyNotify(change: .email(on)),
            ),
            if (email && me.display.threads)
              Setting(
                icon: LucideIcons.messagesSquare,
                title: 'Replies in threads I follow',
                about: 'Every reply, not only mentions.',
                value: notify.emailReplies,
                onChanged: (on) => rust.changeMyNotify(change: .emailReplies(on)),
              ),
          ],
          if (notify.autoReply case final reply?) ...[
            const Divider(),
            const ListHeading('While I’m away'),
            SettingRow(
              LucideIcons.reply,
              'Automatic reply',
              value: reply.on_ ? 'On' : 'Off',
              onTap: () => Navigator.push(
                context,
                MaterialPageRoute<void>(builder: (_) => AutoReplyScreen(reply)),
              ),
            ),
          ],
          const Divider(),
          const ListHeading('What counts as a mention'),
          if (me.profile.firstName case final name when name.isNotEmpty)
            Setting(
              title: 'My first name',
              about: '“$name” in a message.',
              value: notify.firstName,
              onChanged: (on) => rust.changeMyNotify(change: .firstName(on)),
            ),
          Setting(
            title: '@channel, @here and @all',
            about: 'Messages to everyone in a channel.',
            value: notify.everyone,
            onChanged: (on) => rust.changeMyNotify(change: .everyone(on)),
          ),
          const Divider(),
          ListHeading(
            'Keywords',
            about: 'These words count as a mention too. @${me.username} always does.',
          ),
          for (final word in notify.keywords)
            ListTile(
              minTileHeight: 52,
              contentPadding: const .only(left: 16, right: 4),
              title: Text(word),
              trailing: IconButton(
                tooltip: 'Remove $word',
                onPressed: () => rust.changeMyNotify(change: .removeKeyword(word)),
                icon: const Icon(LucideIcons.x, size: 20),
              ),
            ),
          Padding(
            padding: const .fromLTRB(16, 16, 16, 0),
            child: LabeledField(
              label: 'Add a keyword',
              controller: _word,
              action: .done,
              onSubmitted: _add,
              end: IconButton(
                tooltip: 'Add keyword',
                onPressed: _add,
                icon: const Icon(LucideIcons.plus, size: 20),
              ),
            ),
          ),
          const SizedBox(height: 16),
          const Divider(),
          const ListHeading('Hidden'),
          SettingRow(
            LucideIcons.messageSquareOff,
            'Muted words',
            value: _count(choices.mutedWords().length),
            onTap: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const MutedWordsScreen()),
            ),
          ),
          SettingRow(
            LucideIcons.eyeOff,
            'Hidden people',
            value: _count(choices.hiddenPeople().length),
            onTap: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const HiddenPeopleScreen()),
            ),
          ),
          if (notify.toPhones) ...[
            const Divider(),
            const ListHeading('Not getting any?'),
            SettingRow(
              LucideIcons.bellRing,
              'Send a test notification',
              leads: false,
              onTap: () {
                rust.sendTestNotification();
                ScaffoldMessenger.of(context)
                  ..hideCurrentSnackBar()
                  ..showSnackBar(
                    const SnackBar(
                      content: Text('Your server sends you a direct message to test them.'),
                    ),
                  );
              },
            ),
          ],
        ],
      ),
    );
  }
}

/// What answers direct messages while the user is out of office.
class const AutoReplyScreen(final AutoReply now, {super.key}) extends StatefulWidget {
  @override
  State<AutoReplyScreen> createState() => _AutoReplyScreenState();
}

class _AutoReplyScreenState extends State<AutoReplyScreen> with ForAccount {
  late bool _on = widget.now.on_;
  late final _message = TextEditingController(
    text: widget.now.message.isEmpty
        ? 'Hello, I am out of office and unable to respond to messages.'
        : widget.now.message,
  );
  bool _saving = false;

  @override
  void dispose() {
    _message.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    final core = Core.read(context);
    // What was wrong the last time.
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    final wanted = AutoReply(on_: _on, message: _message.text.trim());
    if (wanted != core.me?.notify.autoReply) {
      if (!mayGo('Change it again.')) return;
      setState(() => _saving = true);
      unawaited(rust.changeMyNotify(change: .autoReply(wanted)));
      final saved = await core.answered(
        () => core.me?.notify.autoReply == wanted,
        const Duration(seconds: 30),
      );
      if (!mounted) return;
      if (!saved) return setState(() => _saving = false);
    }
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Automatic reply'),
      bottom: const BarLine(),
      actions: [
        ValueListenableBuilder(
          valueListenable: _message,
          builder: (context, value, _) =>
              BarButton('Save', onPressed: _saving || value.text.trim().isEmpty ? null : _save),
        ),
      ],
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: rowsPadding(context),
      children: [
        SwitchRow(
          'Reply for me',
          about: 'You show as out of office, and nothing notifies you until this is off.',
          value: _on,
          onChanged: (on) => setState(() => _on = on),
        ),
        Padding(
          padding: const .fromLTRB(16, 8, 16, 0),
          child: LabeledField(
            label: 'Message',
            controller: _message,
            sentences: true,
            long: true,
            note: 'Everyone who writes to you directly gets it once a day.',
          ),
        ),
      ],
    ),
  );
}

String _count(int count) => count == 0 ? 'None' : '$count';

/// Words that fold the messages that hold them.
class const MutedWordsScreen({super.key}) extends StatefulWidget {
  @override
  State<MutedWordsScreen> createState() => _MutedWordsScreenState();
}

class _MutedWordsScreenState extends State<MutedWordsScreen> with ForAccount {
  final _word = TextEditingController();
  String? _problem;

  @override
  void dispose() {
    _word.dispose();
    super.dispose();
  }

  void _add() {
    if (_word.text.trim().isEmpty || !mayGo('Add it again.')) return;
    final problem = choices.muteWord(account: account, word: _word.text);
    if (problem == null) _word.clear();
    setState(() => _problem = problem);
  }

  @override
  Widget build(BuildContext context) {
    Core.of(context);
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Muted words'), bottom: const BarLine()),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: rowsPadding(context, top: 16),
        children: [
          const Padding(
            padding: .symmetric(horizontal: 16),
            child: Note(
              'Messages with one of these fold to a line with Show. Your own always show. '
              'They can still notify this phone.',
            ),
          ),
          for (final word in choices.mutedWords())
            ListTile(
              minTileHeight: 52,
              contentPadding: const .only(left: 16, right: 4),
              title: Text(word),
              trailing: IconButton(
                tooltip: 'Remove $word',
                onPressed: () => choices.unmuteWord(word: word),
                icon: const Icon(LucideIcons.x, size: 20),
              ),
            ),
          Padding(
            padding: const .fromLTRB(16, 16, 16, 0),
            child: LabeledField(
              label: 'Add a word or phrase',
              controller: _word,
              action: .done,
              problem: _problem,
              onSubmitted: _add,
              end: IconButton(
                tooltip: 'Add word',
                onPressed: _add,
                icon: const Icon(LucideIcons.plus, size: 20),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// People whose messages fold.
class const HiddenPeopleScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    Core.of(context);
    final people = choices.hiddenPeople();
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Hidden people'), bottom: const BarLine()),
      body: people.isEmpty
          ? const EmptyNote('Nobody is hidden. You can hide someone in their profile.')
          : ListView(
              padding: rowsPadding(context),
              children: [
                for (final person in people)
                  PersonTile(person, onTap: () => showPerson(context, person)),
              ],
            ),
    );
  }
}

String _whenName(NotifyWhen when) => switch (when) {
  .always => 'Always',
  .away => 'When away or offline',
  .offline => 'Only when offline',
};
