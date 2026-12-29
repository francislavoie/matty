import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'files.dart';
import 'src/rust/api/rows.dart';

/// Whether a file is one to listen to, by its name.
bool isAudio(String name) => const {
  'mp3',
  'm4a',
  'aac',
  'wav',
  'ogg',
  'oga',
  'opus',
  'flac',
}.contains(name.split('.').last.toLowerCase());

/// What plays: one file at a time, with what the phone has for it. It goes on
/// while the user reads elsewhere in Matty, and stops when the app is left.
class _Player extends ChangeNotifier {
  static const _channel = MethodChannel('matty/sound');

  /// The file that is open, by its id.
  String? file;
  bool playing = false;

  /// Where it is and how long it is, in milliseconds.
  int at = 0;
  int length = 0;
  Timer? _look;

  late final _app = AppLifecycleListener(onHide: () => unawaited(pause()));

  /// Where the file is from, and which workspace was open there.
  MattyCore? _core;
  int _workspace = 0;

  /// Stops when [core] opens another server: nothing there could stop it.
  void stay(MattyCore core) {
    if (_core != core) {
      _core?.removeListener(_left);
      _core = core..addListener(_left);
    }
    _workspace = core.workspace;
  }

  void _left() {
    if (_core?.workspace == _workspace || file == null) return;
    unawaited(pause());
    file = null;
    notifyListeners();
  }

  /// Plays the file at [path] from its start, or says that the phone cannot.
  Future<bool> open(String id, String path) async {
    _app;
    await pause();
    final long = await _ask('open', {'path': path}) as int?;
    if (long == null) return false;
    file = id;
    at = 0;
    length = long;
    await play();
    return true;
  }

  Future<void> play() async {
    if (at >= length) at = 0;
    playing = await _ask('play', {'at': at}) as bool? ?? false;
    notifyListeners();
    _look?.cancel();
    if (playing) _look = Timer.periodic(const Duration(milliseconds: 200), (_) => _follow());
  }

  Future<void> pause() async {
    _look?.cancel();
    if (!playing) return;
    playing = false;
    notifyListeners();
    await _ask('pause');
  }

  void seek(int to) {
    at = to;
    notifyListeners();
    unawaited(_ask('seek', {'at': to}));
  }

  Future<void> _follow() async {
    final now = await _ask('at') as int?;
    if (!playing) return;
    if (now != null) {
      at = now.clamp(0, length);
      return notifyListeners();
    }
    // At its end, unless something else on the phone took over.
    if (length - at < 600) at = length;
    await pause();
  }

  Future<Object?> _ask(String what, [Map<String, Object>? about]) async {
    try {
      return await _channel.invokeMethod<Object>(what, about);
    } on PlatformException {
      return null;
    }
  }
}

final _player = _Player();

/// `1:05`, or `1:02:05`.
String _clock(int ms) {
  final seconds = ms ~/ 1000;
  String two(int part) => '$part'.padLeft(2, '0');
  final (hours, minutes) = (seconds ~/ 3600, seconds ~/ 60 % 60);
  return hours > 0
      ? '$hours:${two(minutes)}:${two(seconds % 60)}'
      : '$minutes:${two(seconds % 60)}';
}

/// A file to listen to under a message. A tap plays it right there, or stops it.
class const AudioFile(final FileRow file, {super.key}) extends StatelessWidget {
  Future<void> _tap(BuildContext context) async {
    if (_player.file == file.id) return _player.playing ? _player.pause() : _player.play();
    final path = await fetchFile(context, file.id, file.name);
    if (path == null || !context.mounted) return;
    _player.stay(Core.read(context));
    // The phone may have an app for a kind that it cannot play itself.
    if (!await _player.open(file.id, path) && context.mounted) {
      await openFile(context, file.id, file.name);
    }
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _player,
    builder: (context, _) {
      final isOpen = _player.file == file.id;
      final playing = isOpen && _player.playing;
      return FileCard(
        file,
        icon: playing ? LucideIcons.pause : LucideIcons.play,
        action: playing ? 'Pause' : 'Play',
        onTap: () => _tap(context),
        below: isOpen ? const _Place() : null,
        about: isOpen ? '${_clock(_player.at)} of ${_clock(_player.length)}' : null,
      );
    },
  );
}

/// How far it is. Pulling it goes elsewhere in the file.
class const _Place() extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return SizedBox(
      height: 24,
      child: SliderTheme(
        data: SliderThemeData(
          trackHeight: 4,
          thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 6),
          overlayShape: SliderComponentShape.noOverlay,
          activeTrackColor: colors.primary,
          inactiveTrackColor: colors.outlineVariant,
          thumbColor: colors.primary,
        ),
        child: Slider(
          value: _player.at.clamp(0, _player.length).toDouble(),
          max: _player.length.toDouble(),
          semanticFormatterCallback: (at) => _clock(at.round()),
          onChanged: (at) => _player.seek(at.round()),
        ),
      ),
    );
  }
}
