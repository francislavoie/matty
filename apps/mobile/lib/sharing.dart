import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'accounts.dart';
import 'conversation.dart';
import 'core.dart';
import 'files.dart';
import 'forward.dart';
import 'parts.dart';
import 'servers.dart';
import 'src/rust/api/attachments.dart';
import 'src/rust/api/rows.dart';

/// What another app shared.
typedef Shared = ({String text, List<NewAttachment> files, int unread});

/// Takes in what other apps share with Matty: ShareIn.kt on Android, and the
/// Share extension and ShareIn.swift on an iPhone. The phone keeps it until
/// someone is signed in to send it.
class Sharing(final MattyCore _core, final GlobalKey<NavigatorState> _navigator) {
  static const _channel = MethodChannel('matty/share');

  /// What was shared waits for someone to sign in.
  bool _waits = false;
  bool _looking = false;

  void start() {
    _channel.setMethodCallHandler((call) async {
      if (call.method != 'shared') return;
      _waits = false;
      unawaited(look());
    });
    _core.addListener(_follow);
    unawaited(look());
  }

  void dispose() {
    _channel.setMethodCallHandler(null);
    _core.removeListener(_follow);
  }

  /// Whether [link] is how the iPhone's share sheet opens Matty. It says
  /// nothing about what was shared, as any app can open it.
  static bool opens(String link) => switch (Uri.tryParse(link)) {
    Uri(scheme: 'matty', host: 'share') => true,
    _ => false,
  };

  bool get _ready => _core.stage == .open && (_core.loaded || _core.sections.isNotEmpty);

  void _follow() {
    if (_waits && _ready) unawaited(look());
  }

  /// Asks where to put what was shared, if anything was.
  Future<void> look() async {
    if (_looking) return;
    _looking = true;
    try {
      if (await _channel.invokeMethod<bool>('waiting') != true) return;
      await _core.until(() => _core.stage == .signedOut || _ready, const Duration(seconds: 15));
      if (!_ready) {
        if (!_waits && _core.stage == .signedOut) {
          _core.failures.add('Sign in, and then pick where this goes.');
        }
        _waits = true;
        return;
      }
      _waits = false;
      // The sign-in screens close first.
      await WidgetsBinding.instance.endOfFrame;
      // Taken once: the phone hands it over only the first time.
      final shared = _take();
      _navigator.currentState
        ?..popUntil((route) => route.isFirst)
        ..push(MaterialPageRoute<void>(builder: (_) => ShareScreen(shared)));
    } finally {
      _looking = false;
    }
  }

  Future<Shared> _take() async {
    // Until then the server's own limits are not known.
    bool known() => _core.loaded || !_core.online || _core.accounts.open == Accounts.demo;
    await _core.until(known, const Duration(seconds: 5));
    final FileLimits(:count, :size) = fileLimits();
    final taken = await _channel.invokeMapMethod<String, Object?>('take', {
      'count': count,
      'size': size,
    });
    final files = (taken?['files'] as List? ?? const []).cast<Map<Object?, Object?>>();
    return (
      text: (taken?['text'] as String? ?? '').trim(),
      files: [
        for (final file in files)
          (
            path: file['path'] as String? ?? '',
            name: file['name']! as String,
            size: file['size']! as int,
            named: isNamed(file['name']! as String),
          ),
      ],
      unread: taken?['unread'] as int? ?? 0,
    );
  }
}

/// Picks a channel or a person for what another app shared, and opens the
/// conversation with it in the box.
class const ShareScreen(final Future<Shared> shared, {super.key}) extends StatefulWidget {
  @override
  State<ShareScreen> createState() => _ShareScreenState();
}

class _ShareScreenState extends State<ShareScreen> {
  /// What was shared, once the phone has read it.
  Shared? _shared;
  bool _picked = false;

  @override
  void initState() {
    super.initState();
    unawaited(widget.shared.then(_check));
  }

  /// There is nothing to pick a place for when all of it stays out.
  void _check(Shared shared) {
    if (!mounted) return;
    setState(() => _shared = shared);
    final (:text, :files, unread: _) = shared;
    if (text.isNotEmpty) return;
    final Admitted(:taken, :note) = admitFiles(
      files: [for (final file in files) NewFile(name: file.name, size: file.size)],
      held: 0,
    );
    if (taken.contains(true)) return;
    Core.read(context).failures.add(note ?? 'Your phone could not read what was shared.');
    Navigator.pop(context);
  }

  Future<void> _pick(String name, Future<ChannelRow?> Function(BuildContext) channel) async {
    if (_picked) return;
    setState(() => _picked = true);
    final core = Core.read(context);
    final workspace = core.workspace;
    // What is shared is for the server the place was picked on.
    bool stays() => core.workspace == workspace;
    final shared = await widget.shared;
    final row = mounted && stays() ? await channel(context) : null;
    if (mounted && stays() && row != null) {
      await openConversation(
        context,
        row,
        replace: true,
        ready: () => _fill(core, row, shared, stays),
      );
    }
    if (!stays()) core.moved('Share it again.');
    if (!mounted) return;
    if (stays()) return setState(() => _picked = false);
    if (ModalRoute.isCurrentOf(context) ?? false) Navigator.pop(context);
  }

  /// Puts it in the conversation's box, after what the user had written there.
  /// Whether they may write there at all, and the workspace [stays] open.
  static Future<bool> _fill(
    MattyCore core,
    ChannelRow row,
    Shared shared,
    bool Function() stays,
  ) async {
    final id = row.id;
    await core.until(() => !stays() || core.about[id] != null, const Duration(seconds: 1));
    if (!stays()) return false;
    if (!(core.about[id]?.canPost ?? true)) {
      core.failures.add('You cannot write in ${row.name}. Pick another place.');
      return false;
    }
    // Files of a draft stay with it only once they were asked for.
    core.attached(id, '');
    if (shared.text.isNotEmpty) {
      final before = core.draft(id, '')?.text ?? '';
      final text = before.trim().isEmpty ? shared.text : '$before\n${shared.text}';
      core.saveDraft(id, '', text);
      await core.until(
        () => !stays() || core.draft(id, '')?.text == text,
        const Duration(seconds: 1),
      );
      if (!stays()) return false;
    }
    final notes = [
      ?addFiles(core, id, '', shared.files),
      if (shared.unread > 0)
        shared.unread == 1
            ? 'Your phone could not read one of the files.'
            : 'Your phone could not read ${shared.unread} of the files.',
    ];
    if (notes.isNotEmpty) core.failures.add(notes.join(' '));
    return true;
  }

  /// Shares to a place on another server instead.
  Future<void> _switch() async {
    final core = Core.read(context);
    final navigator = Navigator.of(context);
    final accounts = [...core.accounts.all.where((account) => !account.expired)];
    // Someone can have two accounts on one server.
    bool isAlone(SavedAccount account) =>
        accounts.where((other) => other.name == account.name).length == 1;
    final chosen = await pickOne(
      context,
      title: 'Share to a place on',
      choices: [
        for (final account in accounts)
          (account, isAlone(account) ? account.name : '${account.name} · ${account.info.name}'),
      ],
      chosen: core.accounts.current,
    );
    if (chosen == null || chosen == core.accounts.current || !mounted) return;
    await openServer(context, chosen);
    bool here() => core.accounts.open == chosen.key;
    await core.until(() => core.sections.isNotEmpty || !here(), const Duration(seconds: 15));
    if (!here() || !navigator.mounted) return;
    await navigator.push(MaterialPageRoute<void>(builder: (_) => ShareScreen(widget.shared)));
  }

  @override
  Widget build(BuildContext context) {
    final accounts = Core.of(context).accounts;
    return PlaceScreen(
      title: 'Share to',
      busy: _picked && _shared == null,
      onPick: _pick,
      above: accounts.all.where((account) => !account.expired).length < 2
          ? null
          : SettingRow(
              LucideIcons.server,
              'Server',
              value: accounts.current?.name,
              onTap: _picked ? null : _switch,
            ),
    );
  }
}
