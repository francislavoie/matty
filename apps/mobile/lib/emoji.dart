import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// The groups of emoji, in the order the picker lists them.
enum const _Group(final String id, final String label, final IconData icon) {
  own('', 'Custom', LucideIcons.building2),
  smileys('smileys-emotion', 'Smileys and emotion', LucideIcons.smile),
  people('people-body', 'People', LucideIcons.hand),
  animals('animals-nature', 'Animals and nature', LucideIcons.leaf),
  food('food-drink', 'Food and drink', LucideIcons.coffee),
  travel('travel-places', 'Travel and places', LucideIcons.plane),
  activities('activities', 'Activities', LucideIcons.trophy),
  objects('objects', 'Objects', LucideIcons.lightbulb),
  symbols('symbols', 'Symbols', LucideIcons.heart),
  flags('flags', 'Flags', LucideIcons.flag),
}

/// What is offered before the user has picked any emoji.
const usualEmoji = ['+1', 'white_check_mark', 'eyes', 'tada', 'heart'];

/// Asks for an emoji, which comes in the user's skin tone.
Future<EmojiChoice?> pickEmoji(BuildContext context) async {
  final core = Core.read(context);
  final choice = await openSheet<EmojiChoice>(context, (_) => const EmojiPicker());
  if (choice == null) return null;
  core.countEmoji(choice.name);
  return core.toned(choice);
}

class const EmojiPicker({super.key}) extends StatefulWidget {
  @override
  State<EmojiPicker> createState() => _EmojiPickerState();
}

class _EmojiPickerState extends State<EmojiPicker> {
  final _all = rust.emojiChoices();
  late final _groups = {
    for (final group in _Group.values)
      if (_all.where((choice) => choice.group == group.id).toList() case final choices
          when choices.isNotEmpty)
        group: choices,
  };
  final _headings = {for (final group in _Group.values) group: GlobalKey()};
  final _scroll = ScrollController();
  final _list = GlobalKey();
  late _Group _shown = _groups.keys.first;
  String _filter = '';

  /// Two rows of them on most phones, with the [usualEmoji] at first. One that was deleted since is left out.
  late final _used = Core.read(context).oftenEmoji
      .map((name) => _all.where((choice) => choice.name == name).firstOrNull)
      .nonNulls
      .take(14)
      .toList();

  @override
  void initState() {
    super.initState();
    _scroll.addListener(_follow);
  }

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  /// Marks the group whose heading went past the top last.
  void _follow() {
    if (_list.currentContext?.findRenderObject() case final RenderBox list) {
      var shown = _groups.keys.first;
      for (final group in _groups.keys) {
        if (_headings[group]!.currentContext?.findRenderObject() case final RenderBox heading) {
          if (heading.localToGlobal(.zero, ancestor: list).dy <= 8) shown = group;
        }
      }
      if (shown != _shown) setState(() => _shown = shown);
    }
  }

  void _go(_Group group) {
    if (_headings[group]!.currentContext case final heading?) {
      Scrollable.ensureVisible(heading);
      // The last ones cannot come up to the top.
      setState(() => _shown = group);
    }
  }

  @override
  Widget build(BuildContext context) {
    final found = _all.where((choice) => choice.words.contains(_filter)).toList();
    return FractionallySizedBox(
      heightFactor: .7,
      child: Padding(
        padding: .only(bottom: MediaQuery.viewInsetsOf(context).bottom),
        child: Column(
          children: [
            Row(
              children: [
                Expanded(
                  child: SearchBox(
                    'Search emoji',
                    onChanged: (text) => setState(() => _filter = text.toLowerCase()),
                  ),
                ),
                // 44 wide around an emoji of 24: what is seen ends 16 from the side.
                const _ToneButton(),
                // Off the scale: with the 10 inside the button it makes 16.
                const SizedBox(width: 6),
              ],
            ),
            Expanded(
              child: found.isEmpty
                  ? const EmptyNote('No emoji has that name.')
                  : CustomScrollView(
                      key: _list,
                      controller: _scroll,
                      keyboardDismissBehavior: .onDrag,
                      slivers: [
                        if (_filter.isNotEmpty)
                          _grid(found)
                        else ...[
                          if (_used.isNotEmpty) ...[
                            const SliverToBoxAdapter(child: ListHeading('Frequently used')),
                            _grid(_used),
                          ],
                          for (final MapEntry(key: group, value: choices) in _groups.entries) ...[
                            SliverToBoxAdapter(
                              child: ListHeading(group.label, key: _headings[group]),
                            ),
                            _grid(choices),
                          ],
                        ],
                        const SliverPadding(padding: .only(bottom: 8)),
                      ],
                    ),
            ),
            if (_filter.isEmpty) _bar(context),
            SizedBox(height: MediaQuery.paddingOf(context).bottom),
          ],
        ),
      ),
    );
  }

  /// Goes to a group with a tap.
  Widget _bar(BuildContext context) {
    final colors = ColorScheme.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: colors.outlineVariant)),
      ),
      child: Padding(
        padding: const .symmetric(horizontal: 8),
        child: Row(
          children: [
            for (final group in _groups.keys)
              Expanded(
                child: Semantics(
                  button: true,
                  selected: group == _shown,
                  label: group.label,
                  child: InkResponse(
                    onTap: () => _go(group),
                    child: SizedBox(
                      height: 44,
                      child: Icon(
                        group.icon,
                        size: 20,
                        color: group == _shown ? colors.primary : colors.onSurfaceVariant,
                      ),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _grid(List<EmojiChoice> choices) => SliverPadding(
    padding: const .symmetric(horizontal: 12),
    sliver: SliverGrid.builder(
      gridDelegate: const SliverGridDelegateWithMaxCrossAxisExtent(
        maxCrossAxisExtent: 56,
        mainAxisExtent: 44,
      ),
      itemCount: choices.length,
      itemBuilder: (context, index) {
        final choice = choices[index];
        final EmojiChoice(:name, :emoji) = Core.of(context).toned(choice);
        return Semantics(
          button: true,
          label: name.replaceAll('_', ' '),
          excludeSemantics: true,
          onTap: () => Navigator.pop(context, choice),
          child: InkResponse(
            onTap: () => Navigator.pop(context, choice),
            child: Center(
              child: EmojiGlyph(name: name, emoji: emoji, size: 28),
            ),
          ),
        );
      },
    ),
  );
}

/// Shows the skin tone of the emoji, and changes it for all of them.
class const _ToneButton() extends StatelessWidget {
  static const _hands = ['✋', '✋🏻', '✋🏼', '✋🏽', '✋🏾', '✋🏿'];
  static const _names = ['Yellow', 'Light', 'Medium light', 'Medium', 'Medium dark', 'Dark'];

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    return PopupMenuButton<int>(
      tooltip: 'Skin tone',
      initialValue: core.skinTone,
      onSelected: (tone) => core.skinTone = tone,
      itemBuilder: (_) => [
        for (final (tone, hand) in _hands.indexed)
          PopupMenuItem(
            value: tone,
            child: Row(
              spacing: 12,
              children: [
                // Off the scale: an emoji, as large as an icon in a bar.
                Text(hand, style: const TextStyle(fontSize: 24)),
                Text(_names[tone]),
              ],
            ),
          ),
      ],
      child: SizedBox.square(
        dimension: 44,
        child: Center(
          child: Text(
            _hands[core.skinTone],
            textScaler: .noScaling,
            // Off the scale: an emoji, as large as an icon in a bar.
            style: const TextStyle(fontSize: 24),
          ),
        ),
      ),
    );
  }
}

/// The font to draw emoji in. In the font of the letters iPhone draws a few of
/// them, such as ⚠️, as plain signs.
final emojiFont = defaultTargetPlatform == .iOS ? 'Apple Color Emoji' : null;

/// One emoji: a character, or the picture of a server's own.
class const EmojiGlyph({
  super.key,
  required final String name,
  required final String emoji,
  required final double size,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => emoji.isEmpty
      ? EmojiPicture(name, size: size)
      : Text(
          emoji,
          textScaler: .noScaling,
          style: TextStyle(fontFamily: emojiFont, fontSize: size, height: 1.2),
        );
}

/// A server's own emoji. Its picture can come a moment after what it is in, so
/// its place is kept: nothing around it moves when it does. Its name shows
/// only once the picture has not come for a while.
class const EmojiPicture(
  final String name, {
  super.key,
  required final double size,
  final String? label,
}) extends StatefulWidget {
  @override
  State<EmojiPicture> createState() => _EmojiPictureState();
}

class _EmojiPictureState extends State<EmojiPicture> {
  static const _patience = Duration(seconds: 4);
  Timer? _waiting;
  bool _late = false;

  @override
  void initState() {
    super.initState();
    if (!Core.read(context).customEmoji.containsKey(widget.name)) {
      _waiting = Timer(_patience, () => setState(() => _late = true));
    }
  }

  @override
  void dispose() {
    _waiting?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      switch (Core.watch(context, #picture, (core) => core.customEmoji[widget.name])) {
        final picture? => Image.memory(
          picture,
          width: widget.size,
          height: widget.size,
          semanticLabel: widget.label ?? widget.name.replaceAll('_', ' '),
        ),
        null when _late => Text(':${widget.name}:'),
        null => SizedBox.square(dimension: widget.size),
      };
}

/// A name with the emoji of a custom status after it.
class const WithStatus(final StatusLine? status, final Widget name, {super.key})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => switch (notEnded(status)) {
    null => name,
    final status => Row(
      spacing: 8,
      children: [
        Flexible(child: name),
        EmojiGlyph(name: status.name, emoji: status.emoji, size: 16),
      ],
    ),
  };
}
