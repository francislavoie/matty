import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:path_provider/path_provider.dart';

import 'src/rust/api/account.dart' as rust;
import 'src/rust/api/rows.dart' show PhoneRules;

/// Where sessions and settings are kept. It is not in backups of the phone.
const keychain = FlutterSecureStorage(
  iOptions: IOSOptions(accessibility: .first_unlock_this_device),
);

/// The app's folders for its data and for what it can load again.
Future<(Directory, Directory)> appFolders() =>
    (getApplicationSupportDirectory(), getApplicationCacheDirectory()).wait;

/// Someone's account on one server.
class SavedAccount(
  /// What opens it, with its session.
  var String account,
  var rust.AccountInfo info, {

  /// The team shown last.
  var String team = '',

  /// What the user searched for, last first.
  var List<String> searches = const [],

  /// The searches kept to run again, in the order they were pinned.
  var List<String> pinned = const [],

  /// Words marked in one channel's messages, by channel id.
  var Map<String, List<String>> words = const {},

  /// The server ended the session, so the user has to sign in again.
  var bool expired = false,

  /// What the server's admin calls it, or empty until that is known.
  var String site = '',

  /// What the user calls it, or empty.
  var String label = '',

  /// What its admin asked of phones last, once that is known.
  var PhoneRules? rules,
}) {
  String get key => info.key;

  /// What the user knows the server by.
  String get name => label.isEmpty ? realName : label;

  /// The same where the server has to be told from others for sure: its
  /// address, unless the user named it.
  String get exactName => label.isEmpty ? info.host : label;

  /// What it is called for everyone.
  String get realName => site.isEmpty ? info.host : site;
}

/// The accounts on this phone, in the order they were added.
class Accounts {
  /// Stands for the made-up demo workspace in [open].
  static const demo = 'demo';

  static const _name = 'accounts';

  List<SavedAccount> all = const [];

  /// The key of the one shown.
  String? open;

  /// Sessions this phone is done with and their server did not hear about yet,
  /// with when that was.
  final _ending = <String, DateTime>{};

  /// Whether a server may still send notifications for an account that is not
  /// on this phone any more. One that is gone for a week does not keep the
  /// other accounts quiet for good.
  bool get isEnding => _ending.values.any((since) => DateTime.now().difference(since).inDays < 7);

  SavedAccount? get current => all.where((account) => account.key == open).firstOrNull;

  Future<void> load() async {
    Object? kept;
    try {
      kept = jsonDecode(await _read() ?? '{}');
    } on PlatformException {
      // Android cannot read what it kept after some restores and updates. It
      // may also be a passing fault, so nothing is written over it until
      // someone signs in.
      _unread = true;
      return;
    } on FormatException {
      // Nor can anyone read this.
    }
    if (kept case {'open': final String last}) open = last;
    var complete = false;
    if (kept case {'accounts': final List<Object?> accounts}) {
      all = [
        for (final kept in accounts)
          if (kept
              case {
                    'account': final String account,
                    'team': final String team,
                    'expired': final bool expired,
                  } &&
                  final Map<String, Object?> kept)
            if (rust.accountInfo(account: account) case final info?)
              SavedAccount(
                account,
                info,
                team: team,
                searches: [...?(kept['searches'] as List<Object?>?)?.whereType()],
                pinned: [...?(kept['pinned'] as List<Object?>?)?.whereType()],
                words: {
                  for (final MapEntry(key: channel, value: words)
                      in (kept['words'] as Map<String, Object?>? ?? const {}).entries)
                    if (words is List<Object?>) channel: [...words.whereType()],
                },
                expired: expired,
                site: kept['site'] as String? ?? '',
                label: kept['label'] as String? ?? '',
                rules: _rules(kept['rules']),
              ),
      ];
      complete = all.length == accounts.length;
    }
    if (kept case {'ending': final Map<String, Object?> ending}) {
      for (final MapEntry(key: account, value: since) in ending.entries) {
        if (since is int) _ending[account] = .fromMillisecondsSinceEpoch(since);
      }
    }
    if (complete) await _forgetStrays();
    await _finishLeaving();
  }

  static PhoneRules? _rules(Object? kept) {
    if (kept is! Map<String, Object?>) return null;
    bool has(String rule) => kept[rule] == true;
    return PhoneRules(
      unlock: has('unlock'),
      trustedOnly: has('trustedOnly'),
      hideScreen: has('hideScreen'),
      downloads: has('downloads'),
      viewOnly: has('viewOnly'),
      watermark: has('watermark'),
    );
  }

  /// The keychain would not say what it has.
  bool _unread = false;

  /// What the keychain has. One that is busy or still locked may answer a
  /// moment later.
  static Future<String?> _read() async {
    for (var tries = 1; ; tries++) {
      try {
        return await keychain.read(key: _name);
      } on PlatformException {
        if (tries == 3) rethrow;
        await Future<void>.delayed(const Duration(milliseconds: 200));
      }
    }
  }

  /// Ends the sessions that go on because their server could not be reached.
  /// Whether it ended any.
  Future<bool> endSessions() async {
    var ended = false;
    for (final account in [..._ending.keys]) {
      if (!await rust.endSession(account: account)) continue;
      _ending.remove(account);
      await save();
      ended = true;
    }
    return ended;
  }

  /// Whether the phone kept it.
  Future<bool> save() async {
    // Nobody is signed in only because the keychain could not be read.
    if (_unread && all.isEmpty) return false;
    final accounts = [
      for (final saved in all)
        {
          'account': saved.account,
          'team': saved.team,
          'searches': saved.searches,
          'pinned': saved.pinned,
          'words': saved.words,
          'expired': saved.expired,
          'site': saved.site,
          'label': saved.label,
          if (saved.rules case final rules?)
            'rules': {
              'unlock': rules.unlock,
              'trustedOnly': rules.trustedOnly,
              'hideScreen': rules.hideScreen,
              'downloads': rules.downloads,
              'viewOnly': rules.viewOnly,
              'watermark': rules.watermark,
            },
        },
    ];
    final ending = _ending.map((account, since) => MapEntry(account, since.millisecondsSinceEpoch));
    try {
      await keychain.write(
        key: _name,
        value: jsonEncode({'open': open, 'accounts': accounts, 'ending': ending}),
      );
      return true;
    } on PlatformException {
      return false;
    }
  }

  /// Adds an account someone just signed in to, or its new session.
  Future<SavedAccount> add(String account) async {
    // What could not be read before goes on beside it. If it still cannot be,
    // it is lost, but the user is not shut out.
    if (_unread) {
      await load();
      _unread = false;
    }
    final info = rust.accountInfo(account: account)!;
    changeSecret(info.address, info.secret);
    final mark = await _mark(info.key);
    if (mark.existsSync()) await mark.delete();
    _ending.remove(account);
    final known = all.where((other) => other.key == info.key).firstOrNull;
    if (known == null) {
      final added = SavedAccount(account, info);
      all = [...all, added];
      return added;
    }
    // Nobody signs out of the session this one replaces.
    if (known.account != account) _ending[known.account] = .now();
    return known
      ..account = account
      ..expired = false;
  }

  /// Has everything on the server at [address] use another secret for its
  /// proxy, also the sessions that are still to end there. The accounts this
  /// changed.
  List<SavedAccount> changeSecret(String address, String secret) {
    bool isOld(rust.AccountInfo? info) => info?.address == address && info?.secret != secret;
    for (final MapEntry(key: account, value: since) in [..._ending.entries]) {
      if (!isOld(rust.accountInfo(account: account))) continue;
      _ending.remove(account);
      _ending[rust.withSecret(account: account, secret: secret)] = since;
    }
    final changed = [...all.where((account) => isOld(account.info))];
    for (final account in changed) {
      account.account = rust.withSecret(account: account.account, secret: secret);
      account.info = rust.accountInfo(account: account.account)!;
    }
    return changed;
  }

  /// Takes an account off the phone. What it kept there is deleted by whoever
  /// closes it, or else when the app starts next. [endSessions] ends the
  /// session.
  Future<void> remove(SavedAccount account) async {
    all = [...all.where((other) => other != account)];
    _ending[account.account] = .now();
    // First, so closing the app before the server answers does not undo it.
    try {
      await (await _mark(account.key)).create(recursive: true);
    } on FileSystemException {
      // A full phone does not keep anyone signed in.
    }
    await save();
  }

  /// A file that is there from signing out until the app starts next or
  /// someone signs in again. While it is, the session is not opened, even one
  /// the keychain would not let go of.
  static Future<File> _mark(String key) async => File('${(await appFolders()).$1.path}/left/$key');

  /// Deletes the messages that a backup brought an iPhone without the session
  /// to go with them. Not what was in use this week: they hold drafts, for when
  /// the phone lost a session and its owner signs in again.
  Future<void> _forgetStrays() async {
    final (files, cache) = await appFolders();
    final folder = Directory('${files.path}/accounts');
    if (defaultTargetPlatform != .iOS || !folder.existsSync()) return;
    for (final file in folder.listSync().whereType<File>()) {
      final [key, ...end] = file.uri.pathSegments.last.split('.sqlite');
      if (end case [''] when all.every((account) => account.key != key)) {
        if (DateTime.now().difference(file.lastModifiedSync()).inDays < 7) continue;
        await rust.forgetAccount(key: key, files: files.path, cache: cache.path);
      }
    }
  }

  Future<void> _finishLeaving() async {
    final (files, cache) = await appFolders();
    // iPhone keeps the keychain when an app is deleted. Whoever installs it
    // again expects to start over.
    if (all.isNotEmpty && !Directory('${files.path}/accounts').existsSync()) {
      for (final account in all) {
        _ending[account.account] = .now();
      }
      all = const [];
      await save();
    }
    final left = Directory('${files.path}/left');
    if (!left.existsSync()) return;
    for (final mark in left.listSync().whereType<File>()) {
      final key = mark.uri.pathSegments.last;
      // The app was closed before it kept that this one is left.
      for (final account in all.where((account) => account.key == key)) {
        _ending[account.account] = .now();
      }
      all = [...all.where((account) => account.key != key)];
      final gone = await rust.forgetAccount(key: key, files: files.path, cache: cache.path);
      if (await save() && gone) await mark.delete();
    }
  }
}
