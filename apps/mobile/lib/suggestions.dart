import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'emoji.dart';
import 'parts.dart';
import 'src/rust/api/rows.dart';
import 'src/rust/api/suggestions.dart' as rust;

/// The most rows of a list over the box that show without scrolling.
const _whole = 5;

/// What the server adds to a list goes where it moves nothing that is already
/// there: above that while there is room, and the rest below.
List<T> joined<T>(List<T> before, List<T> now, String Function(T row) name) {
  final there = before.map(name).toSet();
  final kept = now.where((row) => there.contains(name(row)));
  final added = now.where((row) => !there.contains(name(row)));
  final room = (_whole - kept.length).clamp(0, _whole);
  return [...added.take(room), ...kept, ...added.skip(room)];
}

/// People, groups, channels and emoji for the word at the cursor of a channel's
/// or a thread's box.
class Suggestions extends ChangeNotifier {
  Suggestions(this._core, this._channel, this._rootId) {
    _workspace = _core.workspace;
    _events = _core.suggestions.stream.listen(_take);
  }

  final MattyCore _core;
  final ChannelRow _channel;
  final String _rootId;
  late final StreamSubscription<CoreEvent_Suggestions> _events;

  /// The workspace this is in. Another can open while the screen closes.
  late final int _workspace;

  List<rust.Suggestion> rows = const [];

  /// The box the user is in, and its text up to the cursor.
  TextEditingController? _box;
  String _before = '';

  /// Runs while a new list waits for the server, to show whole.
  Timer? _wait;

  /// Told with every change in the box, and null when the user leaves it.
  void typed(TextEditingController? box) {
    _box = box;
    final value = box?.value;
    final before = value != null && value.selection.isValid && value.selection.isCollapsed
        ? value.selection.textBefore(value.text)
        : '';
    if (before == _before) return;
    _before = before;
    _wait?.cancel();
    _wait = null;
    if (before.isEmpty || _core.workspace != _workspace) return _show(const []);
    final now = rust.suggestionsFor(
      channelId: _channel.id,
      rootId: _rootId,
      before: before,
      often: _core.oftenEmoji,
    );
    if (rows.isEmpty && now.waiting) {
      _wait = Timer(const Duration(milliseconds: 150), () {
        _wait = null;
        _show(now.rows);
      });
    } else {
      _show(now.rows);
    }
  }

  void _take(CoreEvent_Suggestions event) {
    if (_box == null ||
        event.channelId != _channel.id ||
        event.rootId != _rootId ||
        event.before != _before) {
      return;
    }
    final isNew = _wait != null;
    _wait?.cancel();
    _wait = null;
    _show(isNew ? event.rows : joined(rows, event.rows, (row) => row.value));
  }

  void _show(List<rust.Suggestion> now) {
    if (rows.isEmpty && now.isEmpty) return;
    rows = now;
    notifyListeners();
  }

  /// Puts it in place of the word at the cursor.
  void pick(rust.Suggestion row) {
    final box = _box;
    if (box == null) return;
    if (row.mark case rust.SuggestionMark_Emoji(:final name)) _core.countEmoji(name);
    final rust.Halves(:before, :after) = rust.complete(
      before: _before,
      after: box.text.substring(_before.length),
      value: row.value,
    );
    box.value = TextEditingValue(
      text: '$before$after',
      selection: .collapsed(offset: before.length),
    );
  }

  /// Forgets the box, which goes away. Whoever calls this draws again.
  void close() {
    _wait?.cancel();
    _wait = null;
    _box = null;
    _before = '';
    rows = const [];
  }

  @override
  void dispose() {
    _wait?.cancel();
    _events.cancel();
    super.dispose();
  }
}

/// The suggestions to choose from.
class const SuggestionList(
  final List<rust.Suggestion> rows, {
  super.key,
  required final ValueChanged<rust.Suggestion> onPick,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ChoiceList(
    count: rows.length,
    first: rows.firstOrNull?.value,
    itemBuilder: (context, index) => SuggestionRow(rows[index], onPick: onPick),
  );
}

/// Someone, a channel, a day or an emoji to choose.
class const SuggestionRow(
  final rust.Suggestion row, {
  super.key,
  required final ValueChanged<rust.Suggestion> onPick,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return ChoiceRow(
      title: row.label,
      detail: row.detail,
      leading: SizedBox.square(
        dimension: 32,
        child: switch (row.mark) {
          rust.SuggestionMark_Person(:final userId, :final presence) => PresenceAvatar(
            userId: userId,
            name: row.label,
            presence: presence,
            size: 32,
          ),
          rust.SuggestionMark_Emoji(:final name, :final emoji) => Center(
            child: ExcludeSemantics(
              child: EmojiGlyph(name: name, emoji: emoji, size: 24),
            ),
          ),
          final mark => Icon(
            switch (mark) {
              rust.SuggestionMark_Channel(private: true) => LucideIcons.lock,
              rust.SuggestionMark_Channel() => LucideIcons.hash,
              rust.SuggestionMark_Day() => LucideIcons.calendar,
              _ => LucideIcons.users,
            },
            size: 20,
            color: colors.onSurfaceVariant,
          ),
        },
      ),
      onTap: () => onPick(row),
    );
  }
}

/// All rows are as high as one with two lines, so they stay where they are.
double choiceHeight(BuildContext context) => 12 + MediaQuery.textScalerOf(context).scale(40);

/// Rows to choose from, over the messages and right above the box.
class const ChoiceList({
  super.key,
  required final int count,

  /// What the first row is. Another list starts at its top.
  required final Object? first,
  required final IndexedWidgetBuilder itemBuilder,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (count == 0) return const SizedBox.shrink();
    final colors = ColorScheme.of(context);
    final height = choiceHeight(context);
    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: height * _whole + 1),
      child: Material(
        color: colors.surface,
        shape: Border(top: BorderSide(color: colors.outlineVariant)),
        child: ListView.builder(
          key: ValueKey(first),
          shrinkWrap: true,
          padding: .zero,
          itemExtent: height,
          itemCount: count,
          itemBuilder: itemBuilder,
        ),
      ),
    );
  }
}

/// One of them: a title, with a quiet [hint] after it and [detail] under it.
class const ChoiceRow({
  super.key,
  final Widget? leading,
  required final String title,
  final String hint = '',
  final String detail = '',
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    return MergeSemantics(
      child: Semantics(
        button: true,
        child: InkWell(
          onTap: onTap,
          child: Padding(
            padding: const .symmetric(horizontal: 16),
            child: Row(
              spacing: 12,
              children: [
                ?leading,
                Expanded(
                  child: Column(
                    mainAxisAlignment: .center,
                    crossAxisAlignment: .start,
                    children: [
                      Text.rich(
                        TextSpan(
                          text: title,
                          children: [if (hint.isNotEmpty) TextSpan(text: ' $hint', style: quiet)],
                        ),
                        maxLines: 1,
                        overflow: .ellipsis,
                        style: text.bodyLarge,
                      ),
                      if (detail.isNotEmpty)
                        Text(detail, maxLines: 1, overflow: .ellipsis, style: quiet),
                    ],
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
