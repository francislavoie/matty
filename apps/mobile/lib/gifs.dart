import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Asks for a GIF, and answers with what a message says to show it.
Future<String?> pickGif(BuildContext context) => openSheet(context, (_) => const GifPicker());

class const GifPicker({super.key}) extends StatefulWidget {
  @override
  State<GifPicker> createState() => _GifPickerState();
}

class _GifPickerState extends State<GifPicker> {
  late final StreamSubscription<CoreEvent_Gifs> _answers;
  Timer? _pause;
  String _query = '';

  /// Those found so far, two to a row. Null until the first ones are here.
  List<GifChoice>? _gifs;
  int? _next;
  bool _failed = false;

  @override
  void initState() {
    super.initState();
    _answers = Core.read(context).gifs.stream.listen(_take);
    _ask(0);
  }

  @override
  void dispose() {
    _pause?.cancel();
    _answers.cancel();
    super.dispose();
  }

  void _ask(int offset) => rust.searchGifs(query: _query, offset: offset);

  void _take(CoreEvent_Gifs event) {
    if (event.query != _query || event.offset != (_next ?? 0)) return;
    setState(() {
      _failed = event.failed;
      if (event.failed) return;
      // A page can begin with the last of the one before.
      final known = {for (final gif in _gifs ?? const <GifChoice>[]) gif.text};
      _gifs = [
        ...?_gifs,
        for (final gif in event.rows)
          if (known.add(gif.text)) gif,
      ];
      _next = event.next;
    });
  }

  void _search(String query) {
    if (query == _query) return;
    _query = query;
    _pause?.cancel();
    _pause = Timer(const Duration(milliseconds: 300), () {
      setState(() {
        _gifs = null;
        _next = null;
        _failed = false;
      });
      _ask(0);
    });
  }

  void _again() {
    setState(() => _failed = false);
    _ask(_next ?? 0);
  }

  @override
  Widget build(BuildContext context) => FractionallySizedBox(
    heightFactor: .9,
    child: Padding(
      padding: .only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: Column(
        children: [
          SearchBox('Search GIPHY', onChanged: _search),
          Expanded(child: _found()),
        ],
      ),
    ),
  );

  Widget _found() {
    final gifs = _gifs;
    if (gifs == null) {
      return _failed
          ? Center(
              child: TextButton(
                onPressed: _again,
                child: const Text('Couldn’t load GIFs. Try again'),
              ),
            )
          : const Center(child: CircularProgressIndicator.adaptive());
    }
    if (gifs.isEmpty) return const EmptyNote('No GIFs for that.');
    final rows = (gifs.length + 1) ~/ 2;
    return ListView.builder(
      key: ValueKey(_query),
      // Its last row ends above the home indicator.
      padding: pagePadding(context).copyWith(top: 0),
      keyboardDismissBehavior: .onDrag,
      itemCount: rows + (_next == null ? 0 : 1),
      itemBuilder: (context, index) => index == rows
          ? MoreRow(
              key: ValueKey(('more', _next, _failed)),
              onMore: _failed ? _again : () => _ask(_next!),
              failed: _failed,
            )
          : _Pair(gifs.sublist(index * 2, (index * 2 + 2).clamp(0, gifs.length))),
    );
  }
}

/// Two GIFs beside each other, both as high and whole.
class const _Pair(final List<GifChoice> gifs) extends StatelessWidget {
  static double _shape(GifChoice gif) => switch (gif.image) {
    ImageTile(:final width, :final height) when width > 0 && height > 0 => (width / height).clamp(
      .5,
      2.5,
    ),
    _ => 1,
  };

  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(bottom: 8),
    child: AspectRatio(
      // One alone has half the row.
      aspectRatio: gifs
          .map(_shape)
          .fold(gifs.length == 1 ? _shape(gifs.single) : 0, (a, b) => a + b),
      child: Row(
        crossAxisAlignment: .stretch,
        spacing: 8,
        children: [
          for (final gif in gifs) Expanded(flex: (_shape(gif) * 1000).round(), child: _Tile(gif)),
          if (gifs case [final gif]) Spacer(flex: (_shape(gif) * 1000).round()),
        ],
      ),
    ),
  );
}

class const _Tile(final GifChoice gif) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final bytes = Core.of(context).image(gif.image);
    void pick() => Navigator.pop(context, gif.text);
    return Semantics(
      button: true,
      image: true,
      label: gif.image.name.isEmpty ? 'GIF' : gif.image.name,
      excludeSemantics: true,
      onTap: pick,
      child: GestureDetector(
        onTap: pick,
        child: ClipRSuperellipse(
          borderRadius: const .all(.circular(10)),
          child: ColoredBox(
            color: ColorScheme.of(context).surfaceContainer,
            child: bytes == null
                ? null
                : Image.memory(
                    bytes,
                    fit: .cover,
                    gaplessPlayback: true,
                    errorBuilder: (_, _, _) => const SizedBox.shrink(),
                  ),
          ),
        ),
      ),
    );
  }
}
