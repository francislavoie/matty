import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'emoji.dart';
import 'lists.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// What a message's menu offers before the user has picked any emoji.
const _usual = ['+1', 'white_check_mark', 'eyes', 'tada', 'heart'];

/// The emoji one tap away in a message's menu: those the user picks most, then
/// the usual ones.
List<EmojiChoice> quickEmoji(MattyCore core) {
  final all = {for (final choice in rust.emojiChoices()) choice.name: choice};
  return {...core.usedEmoji, ..._usual}.map((name) => all[name]).nonNulls.take(5).toList();
}

void _react(PostRow post, String name) {
  HapticFeedback.selectionClick();
  rust.toggleReaction(postId: post.id, name: name);
}

/// Adds an emoji the user picked, unless it is theirs already.
void addReaction(PostRow post, String name) {
  if (!post.reactions.any((chip) => chip.name == name && chip.mine)) _react(post, name);
}

/// Asks for an emoji and adds it.
Future<void> pickReaction(BuildContext context, PostRow post) async {
  final core = Core.read(context);
  final account = core.account;
  final choice = await pickEmoji(context);
  // Another account can open meanwhile.
  if (choice != null && core.account == account) addReaction(post, choice.name);
}

/// The emoji under a message. A tap adds the user's own or takes it back,
/// holding one shows who used it, and the last button adds another.
class const Reactions(final PostRow post, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    return Wrap(
      spacing: 6,
      children: [
        for (final chip in post.reactions)
          _Pill(
            label: '${chip.name.replaceAll('_', ' ')}, ${chip.count}',
            chosen: chip.mine,
            onTap: post.canReact ? () => _react(post, chip.name) : null,
            onHold: () => showReactions(context, post, chip.name),
            children: [_Glyph(chip), Text('${chip.count}')],
          ),
        if (post.canReactAnew)
          _Pill(
            label: 'Add reaction',
            onTap: () => pickReaction(lasting(context), post),
            children: [
              Icon(
                LucideIcons.smilePlus,
                size: MediaQuery.textScalerOf(context).scale(18),
                color: quiet,
              ),
            ],
          ),
      ],
    );
  }
}

class const _Glyph(final ReactionChip chip) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => EmojiGlyph(
    name: chip.name,
    emoji: chip.emoji,
    size: MediaQuery.textScalerOf(context).scale(17),
  );
}

/// A round button as high as a line of text, and 44 to a finger.
class const _Pill({
  required final String label,
  required final List<Widget> children,
  final bool chosen = false,
  final VoidCallback? onTap,
  final VoidCallback? onHold,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return Semantics(
      container: true,
      button: onTap != null,
      selected: chosen,
      onTap: onTap,
      onLongPress: onHold,
      onLongPressHint: onHold == null ? null : 'See who reacted',
      label: label,
      excludeSemantics: true,
      child: GestureDetector(
        behavior: .opaque,
        onTap: onTap,
        onLongPress: onHold == null
            ? null
            : () {
                HapticFeedback.mediumImpact();
                onHold!();
              },
        child: Padding(
          padding: const .symmetric(vertical: 7),
          child: Container(
            height: MediaQuery.textScalerOf(context).scale(30),
            padding: const .symmetric(horizontal: 10),
            decoration: ShapeDecoration(
              color: colors.surfaceContainer,
              shape: StadiumBorder(
                side: BorderSide(color: chosen ? colors.primary : Colors.transparent),
              ),
            ),
            child: DefaultTextStyle.merge(
              style: TextTheme.of(context).labelLarge!.copyWith(
                fontWeight: chosen ? .w600 : .w400,
                color: chosen ? colors.primary : null,
              ),
              child: Row(mainAxisSize: .min, spacing: 6, children: children),
            ),
          ),
        ),
      ),
    );
  }
}

/// Who reacted to a message, and with what. It starts with one emoji when
/// [name] says which.
Future<void> showReactions(BuildContext context, PostRow post, [String? name]) {
  final screen = lasting(context);
  return openSheet(screen, (_) => _WhoReacted(post, name, screen));
}

class const _WhoReacted(
  final PostRow post,
  final String? name,

  /// Where someone's profile opens once this is gone.
  final BuildContext screen,
) extends StatefulWidget {
  @override
  State<_WhoReacted> createState() => _WhoReactedState();
}

class _WhoReactedState extends State<_WhoReacted> {
  late String? _name = widget.name;
  late final _people = {
    for (final person in rust.people(
      userIds: {for (final chip in widget.post.reactions) ...chip.by}.toList(),
    ))
      person.id: person,
  };

  @override
  Widget build(BuildContext context) {
    final chips = widget.post.reactions;
    final shown = [
      for (final chip in chips)
        if (_name == null || chip.name == _name) chip,
    ];
    final rows = [
      for (final chip in shown)
        for (final id in chip.by)
          if (_people[id] case final person?) (person, chip),
    ];
    final others = shown.fold(0, (sum, chip) => sum + chip.count) - rows.length;
    return SafeArea(
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          const SheetTitle('Reactions'),
          if (chips.length > 1)
            SingleChildScrollView(
              scrollDirection: .horizontal,
              padding: const .symmetric(horizontal: 20),
              child: Row(
                spacing: 6,
                children: [
                  _Pill(
                    label: 'All',
                    chosen: _name == null,
                    onTap: () => setState(() => _name = null),
                    children: [Text('All ${chips.fold(0, (sum, chip) => sum + chip.count)}')],
                  ),
                  for (final chip in chips)
                    _Pill(
                      label: '${chip.name.replaceAll('_', ' ')}, ${chip.count}',
                      chosen: chip.name == _name,
                      onTap: () => setState(() => _name = chip.name),
                      children: [_Glyph(chip), Text('${chip.count}')],
                    ),
                ],
              ),
            ),
          // As high for every emoji as for all of them, so the sheet stays
          // where it is.
          Flexible(
            child: SizedBox(
              height: 64.0 * chips.fold(0, (sum, chip) => sum + chip.count).clamp(2, 8),
              child: ListView.builder(
                itemCount: rows.length + (others > 0 ? 1 : 0),
                itemBuilder: (context, index) {
                  if (index == rows.length) {
                    return EmptyNote(others == 1 ? 'And 1 other person' : 'And $others others');
                  }
                  final (person, chip) = rows[index];
                  return PersonTile(
                    person,
                    end: _Glyph(chip),
                    onTap: person.id == Core.read(context).me?.id
                        ? null
                        : () {
                            Navigator.pop(context);
                            showPerson(widget.screen, person);
                          },
                  );
                },
              ),
            ),
          ),
        ],
      ),
    );
  }
}
