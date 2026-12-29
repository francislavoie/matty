import 'dart:async';

import 'package:cupertino_ui/cupertino_ui.dart'
    show CupertinoDatePicker, CupertinoSlidingSegmentedControl;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'files.dart';
import 'form.dart';
import 'sign_in.dart';
import 'src/rust/api/actions.dart' show catchUp;
import 'src/rust/api/rows.dart';
import 'theme.dart';

/// Someone's picture, or their initials until it arrives. A [webhook] has its
/// own, or a sign that it is one.
class const Avatar({
  super.key,
  required final String userId,
  required final String name,
  final Webhook? webhook,
  final double size = 40,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final picture = Core.watch(
      context,
      #picture,
      (core) => switch (webhook) {
        null => core.avatars[userId],
        final webhook => core.icon(webhook),
      },
    );
    final without = ColoredBox(
      color: colors.surfaceContainer,
      child: Center(
        child: webhook != null
            ? Icon(LucideIcons.webhook, size: size * .56, color: colors.onSurfaceVariant)
            : Text(
                initials(name),
                textScaler: .noScaling,
                style: TextStyle(
                  fontSize: size * .36,
                  fontWeight: .w600,
                  color: colors.onSurfaceVariant,
                ),
              ),
      ),
    );
    return ExcludeSemantics(
      child: ClipOval(
        child: SizedBox.square(
          dimension: size,
          child: switch (picture) {
            null => without,
            _ when webhook == null => Image.memory(picture, fit: .cover, gaplessPlayback: true),
            _ => Image(
              image: inMessage(picture),
              fit: .cover,
              gaplessPlayback: true,
              errorBuilder: (_, _, _) => without,
            ),
          },
        ),
      ),
    );
  }
}

/// A team's icon, or its initials.
class const TeamTile(
  final String teamId,
  final String name, {
  super.key,
  required final double size,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final icon = Core.watch(context, #icon, (core) => core.teamIcons[teamId]);
    final without = ColoredBox(
      color: colors.primary,
      child: Center(
        child: Text(
          initials(name),
          textScaler: .noScaling,
          style: TextStyle(fontSize: size * .44, fontWeight: .w600, color: colors.onPrimary),
        ),
      ),
    );
    return ExcludeSemantics(
      child: ClipRSuperellipse(
        borderRadius: .circular(size * .28),
        child: SizedBox.square(
          dimension: size,
          child: icon == null
              ? without
              : Image.memory(
                  icon,
                  fit: .cover,
                  gaplessPlayback: true,
                  errorBuilder: (_, _, _) => without,
                ),
        ),
      ),
    );
  }
}

/// Says that a bot or an integration wrote a message. They choose their names,
/// so it goes where a long one cannot push it away.
class const BotTag({super.key}) extends StatelessWidget {
  /// The same at the start of a line of text.
  static final InlineSpan span = WidgetSpan(
    alignment: .middle,
    child: Padding(
      padding: const .only(right: 8),
      // It grows with the line it is in.
      child: MediaQuery.withNoTextScaling(child: const BotTag()),
    ),
  );

  @override
  Widget build(BuildContext context) => const _Tag('BOT', spoken: 'Bot');
}

/// Says that someone is from outside, or an admin of the server.
class const PersonTags(
  final PersonRow person, {
  super.key,

  /// Only what others should mind when they write.
  final bool brief = false,
}) extends StatelessWidget {
  static bool has(PersonRow person) => person.bot || person.guest || person.serverAdmin;

  @override
  Widget build(BuildContext context) => Row(
    mainAxisSize: .min,
    spacing: 4,
    children: [
      if (person.bot) const BotTag(),
      if (person.guest) const _Tag('GUEST', spoken: 'Guest'),
      if (person.serverAdmin && !brief) const _Tag('SYSTEM ADMIN', spoken: 'System admin'),
    ],
  );
}

/// Says that the server sent a message for someone who is out of office.
class const AutoReplyTag({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => const _Tag('AUTOMATIC REPLY', spoken: 'Automatic reply');
}

class const _Tag(final String label, {required final String spoken}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return DecoratedBox(
      decoration: ShapeDecoration(
        color: colors.surfaceContainer,
        shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(4))),
      ),
      child: Padding(
        padding: const .symmetric(horizontal: 4),
        child: MediaQuery.withClampedTextScaling(
          maxScaleFactor: 1.34,
          child: Text(
            label,
            semanticsLabel: spoken,
            style: TextTheme.of(context).bodySmall!
                .copyWith(fontWeight: .w600, color: colors.onSurfaceVariant),
          ),
        ),
      ),
    );
  }
}

/// Someone's picture with a dot that says whether they are here.
class const PresenceAvatar({
  super.key,
  required final String userId,
  required final String name,
  required final Presence? presence,
  final double size = 40,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final dot = switch (size) {
      < 32 => 12.0,
      < 60 => 14.0,
      _ => 20.0,
    };
    return Stack(
      clipBehavior: .none,
      children: [
        Avatar(userId: userId, name: name, size: size),
        if (presence != null)
          Positioned(
            // On the edge of the circle.
            right: size * .146 - dot / 2,
            bottom: size * .146 - dot / 2,
            child: Container(
              width: dot,
              height: dot,
              padding: const .all(2),
              decoration: ShapeDecoration(
                color: ColorScheme.of(context).surface,
                shape: const CircleBorder(),
              ),
              child: PresenceDot(presence),
            ),
          ),
      ],
    );
  }
}

/// Whether someone is here, as a color. It is a ring when they are not.
class const PresenceDot(final Presence? presence, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final dark = colors.brightness == .dark;
    final color = switch (presence) {
      .online => dark ? const Color(0xff4cc26b) : const Color(0xff1f8a3b),
      .away => dark ? const Color(0xfff0b13c) : const Color(0xffb87400),
      .busy => colors.error,
      .offline || .out || null => colors.outline,
    };
    return SizedBox.square(
      dimension: 12,
      child: DecoratedBox(
        decoration: BoxDecoration(
          shape: .circle,
          color: presence == .offline || presence == .out ? null : color,
          border: .all(color: color, width: 2),
        ),
      ),
    );
  }
}

/// The word for a [PresenceAvatar]'s dot, for a screen reader.
String? presenceWord(Presence? presence) => switch (presence) {
  .online => 'Online',
  .away => 'Away',
  .busy => 'Do not disturb',
  .offline => 'Offline',
  .out => 'Out of office',
  null => null,
};

/// What a part of a list is about, and what can be done with all of it.
class const ListHeading(
  final String text, {
  super.key,

  /// Something to know about all of it, below.
  final String? about,
  final Widget? end,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: end == null ? const .fromLTRB(16, 16, 16, 4) : const .only(left: 16, top: 4, right: 4),
    child: Row(
      children: [
        Expanded(
          child: Column(
            crossAxisAlignment: .start,
            spacing: 4,
            children: [
              Semantics(
                header: true,
                child: Text(
                  text,
                  style: TextTheme.of(context).labelLarge!
                      .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
                ),
              ),
              if (about case final about?) Note(about),
            ],
          ),
        ),
        ?end,
      ],
    ),
  );
}

/// The space around rows that go from side to side of a screen. The last one
/// ends 16 above the bottom, or above the line there that closes the app.
EdgeInsets rowsPadding(BuildContext context, {double top = 0}) =>
    .only(top: top, bottom: 16 + MediaQuery.paddingOf(context).bottom);

/// The same around text and boxes to fill in.
EdgeInsets pagePadding(BuildContext context) =>
    .fromLTRB(16, 16, 16, 16 + MediaQuery.paddingOf(context).bottom);

/// An icon at the start of small text that can have more lines. It is in the
/// middle of the first one, however large the text.
class const LineIcon(
  final IconData icon, {
  super.key,
  required final TextStyle style,
  final Color? color,
  final double size = 16,
  final String? label,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox(
    height: MediaQuery.textScalerOf(context).scale(style.fontSize!) * style.height!,
    child: OverflowBox(
      maxHeight: .infinity,
      fit: .deferToChild,
      child: Icon(icon, size: size, color: color ?? style.color, semanticLabel: label),
    ),
  );
}

/// The end of a list that goes on. It asks for more when it comes on screen.
class const MoreRow({
  super.key,
  required final VoidCallback onMore,

  /// More could not be loaded.
  final bool failed = false,
}) extends StatefulWidget {
  @override
  State<MoreRow> createState() => _MoreRowState();
}

class _MoreRowState extends State<MoreRow> {
  @override
  void initState() {
    super.initState();
    if (!widget.failed) widget.onMore();
  }

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: 60),
    child: Center(
      child: widget.failed
          ? TextButton(onPressed: widget.onMore, child: const Text('Couldn’t load more. Try again'))
          : const CircularProgressIndicator.adaptive(),
    ),
  );
}

/// The box at the top of a list that narrows it.
class const SearchBox(
  final String hint, {
  super.key,
  final ValueChanged<String>? onChanged,

  /// Told what is written when the user presses Search.
  final ValueChanged<String>? onSearch,

  /// Holds what is written, for a screen that writes in it too.
  final TextEditingController? controller,
  final FocusNode? focusNode,
  final bool autofocus = false,
}) extends StatefulWidget {
  @override
  State<SearchBox> createState() => _SearchBoxState();
}

class _SearchBoxState extends State<SearchBox> {
  late final _text = widget.controller ?? TextEditingController();
  late final _focus = widget.focusNode ?? FocusNode();

  @override
  void initState() {
    super.initState();
    // Only for other words: the cursor moving is a change to the box too.
    var last = _text.text.trim();
    _text.addListener(() {
      final now = _text.text.trim();
      if (now == last) return;
      last = now;
      widget.onChanged?.call(now);
    });
  }

  @override
  void dispose() {
    if (widget.controller == null) _text.dispose();
    if (widget.focusNode == null) _focus.dispose();
    super.dispose();
  }

  /// Leaves the box ready for other words, as iOS does.
  void _clear() {
    _text.clear();
    _focus.requestFocus();
  }

  @override
  Widget build(BuildContext context) {
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    return Padding(
      padding: const .fromLTRB(16, 4, 16, 8),
      child: TextField(
        controller: _text,
        focusNode: _focus,
        autofocus: widget.autofocus,
        textInputAction: .search,
        onSubmitted: (text) => widget.onSearch?.call(text.trim()),
        autocorrect: false,
        decoration: InputDecoration(
          hintText: widget.hint,
          prefixIcon: Padding(
            padding: const .only(left: 12, right: 8),
            child: Icon(LucideIcons.search, size: 20, color: quiet),
          ),
          prefixIconConstraints: const BoxConstraints(),
          suffixIcon: ValueListenableBuilder(
            valueListenable: _text,
            builder: (context, value, _) => value.text.isEmpty
                ? const SizedBox.shrink()
                : IconButton(
                    tooltip: 'Clear',
                    onPressed: _clear,
                    icon: Icon(LucideIcons.x, size: 20, color: quiet),
                  ),
          ),
          suffixIconConstraints: const BoxConstraints(),
          contentPadding: const .symmetric(vertical: fieldInset),
          border: const OutlineInputBorder(borderRadius: .all(.circular(10)), borderSide: .none),
        ),
      ),
    );
  }
}

/// iOS's own segmented control at its own size, 32 high. The space around it
/// takes taps too, so each choice is still 44 high to a finger.
class const ChoiceBar<T extends Object>(
  final T chosen, {
  super.key,
  required final Map<T, String> choices,
  required final ValueChanged<T> onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final style = TextTheme.of(context).bodySmall!;
    final dark = colors.brightness == .dark;
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 44),
      child: Stack(
        alignment: .center,
        children: [
          Positioned.fill(
            child: Row(
              crossAxisAlignment: .stretch,
              children: [
                for (final MapEntry(key: choice, value: label) in choices.entries)
                  Expanded(
                    child: Semantics(
                      button: true,
                      selected: choice == chosen,
                      label: label,
                      child: GestureDetector(behavior: .opaque, onTap: () => onChanged(choice)),
                    ),
                  ),
              ],
            ),
          ),
          ExcludeSemantics(
            child: SizedBox(
              width: .infinity,
              child: CupertinoSlidingSegmentedControl<T>(
                groupValue: chosen,
                backgroundColor: colors.surfaceContainer,
                thumbColor: dark ? colors.outlineVariant : colors.surface,
                onValueChanged: (choice) => onChanged(choice!),
                children: {
                  for (final MapEntry(key: choice, value: label) in choices.entries)
                    choice: Text(
                      label,
                      maxLines: 1,
                      overflow: .ellipsis,
                      style: style.copyWith(fontWeight: choice == chosen ? .w600 : .w500),
                    ),
                },
              ),
            ),
          ),
        ],
      ),
    );
  }
}

/// What a list is narrowed to, and the way to change it.
class const Narrow(final String label, {super.key, required final VoidCallback onPressed})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => TextButton.icon(
    onPressed: onPressed,
    iconAlignment: .end,
    icon: const Icon(LucideIcons.chevronDown, size: 16),
    label: Text(label),
  );
}

/// Every [Narrow] above a list, in one row that scrolls sideways. Nothing
/// without any.
class const NarrowBar(final List<Widget> children, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Align(
    alignment: .centerStart,
    heightFactor: 1,
    child: SingleChildScrollView(
      scrollDirection: .horizontal,
      // Off the scale: with the buttons' own, their words are 16 from the side.
      padding: const .symmetric(horizontal: 6),
      child: Row(children: children),
    ),
  );
}

/// A channel's name in a list from more than one channel.
String listedName(ChannelRow channel) =>
    channel.archived ? '${channel.name} (Archived)' : channel.name;

/// LL for Lumen Labs.
String initials(String name) =>
    name.split(' ').where((word) => word.isNotEmpty).take(2).map((w) => w.characters.first).join();

/// A count of mentions, for a screen reader.
String mentionWords(int count) => count == 1 ? '1 mention' : '$count mentions';

/// How many messages mention the user.
class const MentionBadge(
  final int count, {
  super.key,

  /// It sits on a picture.
  final bool small = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    label: mentionWords(count),
    excludeSemantics: true,
    child: small
        // The picture does not grow with the text either.
        ? MediaQuery.withNoTextScaling(child: Badge.count(count: count, maxCount: 99))
        : Badge.count(
            count: count,
            largeSize: 20,
            // Off the scale: a number of one digit makes a circle.
            padding: const .symmetric(horizontal: 6),
            textStyle: TextTheme.of(context).bodySmall!.copyWith(fontWeight: .w600),
          ),
  );
}

/// Says that something is unread: how many mentions wait there, or else a dot.
/// Nothing when all of it was read.
class const UnreadMark({
  super.key,
  required final int mentions,
  required final bool unread,

  /// It sits on a picture.
  final bool small = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    if (mentions > 0) return MentionBadge(mentions, small: small);
    if (!unread) return const SizedBox.shrink();
    return Semantics(
      label: 'Unread',
      child: Container(
        width: 8,
        height: 8,
        decoration: ShapeDecoration(
          color: ColorScheme.of(context).primary,
          shape: const CircleBorder(),
        ),
      ),
    );
  }
}

/// A word between two lines, such as the day above its first message.
class const LabeledLine(final String label, {super.key, final Color? color})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final line = Expanded(child: Divider(color: color));
    return Semantics(
      container: true,
      header: true,
      child: Padding(
        padding: const .fromLTRB(16, 12, 16, 4),
        child: Row(
          spacing: 12,
          children: [
            line,
            ConstrainedBox(
              constraints: BoxConstraints(maxWidth: MediaQuery.widthOf(context) - 120),
              child: Text(
                label,
                textAlign: .center,
                style: TextTheme.of(context).bodySmall!.copyWith(
                  fontWeight: .w600,
                  color: color ?? ColorScheme.of(context).onSurfaceVariant,
                ),
              ),
            ),
            line,
          ],
        ),
      ),
    );
  }
}

/// What a sheet is pulled down by.
class const SheetHandle({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: 36,
    height: 4,
    margin: const .symmetric(vertical: 8),
    decoration: ShapeDecoration(
      color: ColorScheme.of(context).outlineVariant,
      shape: const StadiumBorder(),
    ),
  );
}

/// One thing to do in a sheet.
class const SheetAction(
  final IconData? icon,
  final String label, {
  super.key,
  required final VoidCallback onTap,
  final Widget? trailing,

  /// Something in it is unread.
  final bool strong = false,
  final bool danger = false,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return ListTile(
      minTileHeight: 52,
      leading: Icon(icon, size: 20, color: danger ? colors.error : colors.onSurfaceVariant),
      title: Text(
        label,
        semanticsLabel: strong ? 'Unread, $label' : null,
        style: TextTheme.of(context).bodyLarge!
            .copyWith(color: danger ? colors.error : null, fontWeight: strong ? .w600 : null),
      ),
      trailing: trailing,
      onTap: onTap,
    );
  }
}

/// The few things done most, side by side.
class const ActionBoxes(
  final List<({IconData icon, String label, bool on, VoidCallback onTap})> actions, {
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return Padding(
      padding: const .all(16),
      child: Row(
        spacing: 8,
        children: [
          for (final (:icon, :label, :on, :onTap) in actions)
            Expanded(
              child: Semantics(
                button: true,
                toggled: on ? true : null,
                child: Material(
                  color: on ? colors.primaryContainer : colors.surfaceContainer,
                  borderRadius: .circular(10),
                  clipBehavior: .antiAlias,
                  child: InkWell(
                    onTap: onTap,
                    child: Padding(
                      padding: const .symmetric(horizontal: 4, vertical: 12),
                      child: Column(
                        spacing: 8,
                        children: [
                          Icon(
                            icon,
                            size: 20,
                            color: on ? colors.onPrimaryContainer : colors.onSurfaceVariant,
                          ),
                          Text(
                            label,
                            maxLines: 1,
                            overflow: .ellipsis,
                            // Four fit side by side, so these grow only a little.
                            textScaler: MediaQuery.textScalerOf(context).clamp(maxScaleFactor: 1.2),
                            style: TextTheme.of(context).bodySmall!.copyWith(
                              fontWeight: .w500,
                              color: on ? colors.onPrimaryContainer : colors.onSurface,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

/// A custom status, unless its time has passed.
StatusLine? notEnded(StatusLine? status) => switch (status) {
  StatusLine(:final until) when until > 0 && until < DateTime.now().millisecondsSinceEpoch => null,
  final status => status,
};

/// A context for what a sheet starts, when a row in a list opens it. The row can
/// be gone by the time the user has chosen.
BuildContext lasting(BuildContext row) => Navigator.of(row).context;

/// Shows something on a sheet from the bottom, which can be pulled down by its
/// handle. All sheets start here, so that they look and move the same.
Future<T?> openSheet<T>(BuildContext context, WidgetBuilder builder) => showModalBottomSheet<T>(
  context: context,
  isScrollControlled: true,
  useSafeArea: true,
  sheetAnimationStyle: MediaQuery.reduceMotionOf(context) ? .noAnimation : null,
  builder: (context) => Column(
    mainAxisSize: .min,
    children: [
      const SheetHandle(),
      Flexible(child: Builder(builder: builder)),
    ],
  ),
);

/// What is on a sheet, which scrolls when it does not fit.
class const SheetRows(final List<Widget> children, {super.key, final double bottom = 0})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SafeArea(
    child: SingleChildScrollView(
      padding: .only(bottom: bottom),
      child: Column(mainAxisSize: .min, crossAxisAlignment: .stretch, children: children),
    ),
  );
}

/// Shows [rows] on a sheet. What they do starts with `close`, which takes the
/// sheet away first.
Future<void> showSheet(
  BuildContext context,
  List<Widget> Function(BuildContext context, void Function(VoidCallback then) close) rows,
) => openSheet(
  context,
  (context) => SheetRows(
    rows(context, (then) {
      Navigator.pop(context);
      then();
    }),
  ),
);

/// Copies [text], for a sheet of things to do. [what] names it.
(IconData, String, VoidCallback) copyAction(BuildContext screen, String what, String text) => (
  LucideIcons.copy,
  'Copy ${what.toLowerCase()}',
  () {
    Clipboard.setData(ClipboardData(text: text));
    say(screen, '$what copied');
  },
);

/// Holding it down offers to copy [text], as [what].
class const Copied(final String what, final String text, {super.key, required final Widget child})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    label: what,
    child: GestureDetector(
      behavior: .opaque,
      onLongPress: () {
        HapticFeedback.mediumImpact();
        final screen = lasting(context);
        showActions(screen, what, [copyAction(screen, what, text)]);
      },
      child: child,
    ),
  );
}

/// Things to do with [title], on a sheet. [about] says more about it, and [last]
/// takes something away.
Future<void> showActions(
  BuildContext context,
  String title,
  List<(IconData, String, VoidCallback)> actions, {
  String about = '',
  (String, VoidCallback)? last,
  IconData lastIcon = LucideIcons.trash2,
}) => showSheet(
  context,
  (context, close) => [
    SheetTitle(title, about: about),
    for (final (icon, label, act) in actions) SheetAction(icon, label, onTap: () => close(act)),
    if (last case (final label, final act)?)
      SheetAction(lastIcon, label, danger: true, onTap: () => close(act)),
  ],
);

/// A list that asks the server for what was missed when it is pulled down.
class const PullToCatchUp({
  required final Widget child,
  final Future<void> Function() ask = catchUp,
  super.key,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => RefreshIndicator.adaptive(
    onRefresh: () async {
      unawaited(ask());
      // What was missed comes on its own, as it always does.
      await Future<void>.delayed(const Duration(milliseconds: 800));
    },
    child: child,
  );
}

/// One of a few things to choose from, with a tick when it is the one.
class const PickRow(
  final String label, {
  super.key,
  required final bool chosen,
  final bool enabled = true,
  final double height = 52,
  final Widget? leading,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ListTile(
    minTileHeight: height,
    enabled: enabled,
    selected: chosen,
    leading: leading,
    title: Text(label, style: TextTheme.of(context).bodyLarge),
    trailing: chosen ? const Icon(LucideIcons.check, size: 20) : null,
    onTap: onTap,
  );
}

/// The icon of a channel of some kind, as on the desktop and in Mattermost.
IconData channelIcon(ChannelKind kind) => switch (kind) {
  .public => LucideIcons.hash,
  .private => LucideIcons.lock,
  .group => LucideIcons.users,
  .direct => LucideIcons.userRound,
};

/// What an empty list says, where the list could be pulled when it had rows:
/// it still can, so that what is missing can be asked for.
class const EmptyPull(final String text, {super.key, final Future<void> Function() ask = catchUp})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => PullToCatchUp(
    ask: ask,
    child: ListView(
      physics: const AlwaysScrollableScrollPhysics(),
      padding: .zero,
      children: [EmptyNote(text)],
    ),
  );
}

/// What an empty screen says.
class const EmptyNote(final String text, {super.key, final EdgeInsets padding = const .all(32)})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Container(
    width: .infinity,
    padding: padding,
    child: Text(
      text,
      textAlign: .center,
      style: TextTheme.of(context).bodyMedium!
          .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
    ),
  );
}

/// What a screen does, in words at the end of its title bar. The bar does not
/// grow with the text, so like its title this stops growing too.
class const BarButton(final String label, {super.key, required final VoidCallback? onPressed})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => MediaQuery.withClampedTextScaling(
    maxScaleFactor: 1.34,
    child: TextButton(onPressed: onPressed, child: Text(label)),
  );
}

/// What a row starts with. All rows give it this width, so that their words
/// begin below each other, whatever it is.
class const Lead(final Widget child, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox(
    width: 24,
    child: Align(alignment: .centerStart, heightFactor: 1, child: child),
  );
}

/// A line of settings: what it is, and how it is set.
class const SettingRow(
  final IconData icon,
  final String label, {
  super.key,
  final String? value,

  /// A tap leads to more, rather than doing something at once.
  final bool leads = true,
  final VoidCallback? onTap,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    final text = TextTheme.of(context);
    return Semantics(
      container: true,
      button: onTap != null,
      child: InkWell(
        onTap: onTap,
        child: Container(
          constraints: const BoxConstraints(minHeight: 52),
          padding: const .symmetric(horizontal: 16, vertical: 8),
          child: Row(
            spacing: 12,
            children: [
              Lead(Icon(icon, size: 20, color: quiet)),
              Expanded(
                // The value goes below its label when both do not fit.
                child: Wrap(
                  alignment: .spaceBetween,
                  crossAxisAlignment: .center,
                  spacing: 12,
                  children: [
                    Text(label, style: text.bodyLarge),
                    if (value case final value?)
                      Text(value, style: text.bodyMedium!.copyWith(color: quiet)),
                  ],
                ),
              ),
              if (leads && onTap != null) Icon(LucideIcons.chevronRight, size: 16, color: quiet),
            ],
          ),
        ),
      ),
    );
  }
}

/// A screen with its bar. On its side, a phone has its camera in the way of
/// what is at the edge, so the screen stays clear of it, as its bar does.
class const Screen({super.key, final PreferredSizeWidget? appBar, final Widget? body})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => OwnKeyboard(
    child: Scaffold(
      appBar: appBar,
      body: SafeArea(top: false, bottom: false, child: body ?? const SizedBox()),
    ),
  );
}

/// Makes room for the keyboard only when a field in [child] opened it. The
/// keyboard of the screen before is still closing when the next one comes, and
/// Android says that it is gone only once it is: what sits at the bottom would
/// hang in the middle until then.
class const OwnKeyboard({super.key, required final Widget child}) extends StatefulWidget {
  @override
  State<OwnKeyboard> createState() => _OwnKeyboardState();
}

class _OwnKeyboardState extends State<OwnKeyboard> {
  bool _own = false;
  bool _focused = false;

  void _onFocus(bool focused) {
    _focused = focused;
    if (focused && !_own) setState(() => _own = true);
  }

  @override
  Widget build(BuildContext context) {
    final media = MediaQuery.of(context);
    if (media.viewInsets.bottom == 0) _own = _focused;
    return MediaQuery(
      data: _own
          ? media
          : media.copyWith(
              viewInsets: media.viewInsets.copyWith(bottom: 0),
              padding: media.padding.copyWith(bottom: media.viewPadding.bottom),
            ),
      child: Focus(
        canRequestFocus: false,
        skipTraversal: true,
        includeSemantics: false,
        onFocusChange: _onFocus,
        child: widget.child,
      ),
    );
  }
}

/// The line under a screen's title.
class const BarLine({super.key}) extends StatelessWidget implements PreferredSizeWidget {
  @override
  Size get preferredSize => const .fromHeight(1);

  @override
  Widget build(BuildContext context) => const Divider();
}

/// Says that the server cannot be reached, while it cannot.
class const OfflineNote({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    if (core.online) return const SizedBox.shrink();
    final colors = ColorScheme.of(context);
    final server = core.needsSecret ? core.accounts.current?.info : null;
    final style = TextTheme.of(context).bodySmall!.copyWith(color: colors.onSurfaceVariant);
    return Semantics(
      liveRegion: true,
      child: Material(
        color: colors.surfaceContainer,
        child: server != null
            ? InkWell(
                onTap: () => Navigator.push(
                  context,
                  MaterialPageRoute<void>(builder: (_) => SecretScreen(server)),
                ),
                child: Container(
                  width: .infinity,
                  constraints: const BoxConstraints(minHeight: 44),
                  padding: const .symmetric(horizontal: 16, vertical: 8),
                  alignment: .center,
                  child: Text.rich(
                    TextSpan(
                      text: 'The server has a new authentication secret. ',
                      children: [
                        TextSpan(
                          text: 'Enter it',
                          style: TextStyle(color: colors.primary),
                        ),
                      ],
                    ),
                    textAlign: .center,
                    style: style,
                  ),
                ),
              )
            : Container(
                width: .infinity,
                padding: const .symmetric(horizontal: 16, vertical: 8),
                child: Text('No connection. Trying again…', textAlign: .center, style: style),
              ),
      ),
    );
  }
}

/// What a sheet is about, under its handle.
class const SheetTitle(final String title, {super.key, final String about = ''})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return Padding(
      padding: const .fromLTRB(16, 4, 16, 8),
      child: Column(
        crossAxisAlignment: .start,
        children: [
          Semantics(header: true, child: Text(title, style: text.titleMedium)),
          if (about.isNotEmpty)
            Text(
              about,
              style: text.bodyMedium!.copyWith(color: ColorScheme.of(context).onSurfaceVariant),
            ),
        ],
      ),
    );
  }
}

/// The dot the user marked a channel with, or an empty ring for none.
class const TagDot(final ColorTag? tag, {super.key, final double size = 8})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    label: tag == null ? null : 'Tagged ${tag!.label}',
    child: SizedBox.square(
      dimension: size,
      child: DecoratedBox(
        decoration: BoxDecoration(
          shape: .circle,
          color: tag == null ? null : Color(0xFF000000 | tag!.color),
          border: tag == null
              ? .all(color: ColorScheme.of(context).outlineVariant, width: 1.5)
              : null,
        ),
      ),
    ),
  );
}

/// A name with its dot after it, if it has one.
class const Tagged(final ColorTag? tag, final Widget name, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => switch (tag) {
    null => name,
    final tag => Row(
      spacing: 8,
      children: [
        Flexible(child: name),
        TagDot(tag),
      ],
    ),
  };
}

/// Asks for one of a few things, on a sheet from the bottom.
Future<T?> pickOne<T>(
  BuildContext context, {
  required String title,
  required List<(T, String)> choices,
  T? chosen,
  Widget Function(T choice)? leading,
}) => openSheet(
  context,
  (context) => SheetRows([
    SheetTitle(title),
    for (final (choice, label) in choices)
      PickRow(
        label,
        chosen: choice == chosen,
        leading: leading?.call(choice),
        onTap: () => Navigator.pop(context, choice),
      ),
  ]),
);

/// Asks for one of a few moments, or another one with [pickTime].
Future<DateTime?> pickMoment(
  BuildContext context, {
  required String title,
  required List<(DateTime, String)> choices,
  DateTime? start,
}) async {
  final another = DateTime(0);
  final picked = await pickOne(
    context,
    title: title,
    choices: [...choices, (another, 'Another time')],
  );
  if (picked != another || !context.mounted) return picked == another ? null : picked;
  return pickTime(context, title: title, start: start);
}

/// Asks for a moment that has not passed yet. It begins at [start], or else at
/// the next full hour.
Future<DateTime?> pickTime(BuildContext context, {required String title, DateTime? start}) {
  final now = DateTime.now();
  return pickDate(
    context,
    title: title,
    withTime: true,
    start: start != null && start.isAfter(now)
        ? start
        : DateTime(now.year, now.month, now.day, now.hour + 1),
    first: now,
    last: now.add(const Duration(days: 365)),
  );
}

/// Asks for a day up to today or [to].
Future<DateTime?> pickDay(
  BuildContext context, {
  required String title,
  DateTime? from,
  DateTime? to,
}) {
  final now = DateTime.now();
  return pickDate(
    context,
    title: title,
    withTime: false,
    start: DateTime(now.year, now.month, now.day),
    first: from,
    last: to ?? now,
  );
}

/// Android's clock shows the half of the day in the color of the chosen hour,
/// not in the one that marks a mention.
Widget _clock(BuildContext context, Widget? clock) {
  final colors = ColorScheme.of(context);
  Color half(Set<WidgetState> states, Color chosen, Color other) =>
      states.contains(WidgetState.selected) ? chosen : other;
  return TimePickerTheme(
    data: TimePickerThemeData(
      dayPeriodColor: WidgetStateColor.resolveWith(
        (states) => half(states, colors.primary, Colors.transparent),
      ),
      dayPeriodTextColor: WidgetStateColor.resolveWith(
        (states) => half(states, colors.onPrimary, colors.onSurfaceVariant),
      ),
    ),
    child: clock!,
  );
}

/// Asks for a day, and a time on it, between [first] and [last]: with wheels on
/// an iPhone, and a calendar and a clock on Android.
Future<DateTime?> pickDate(
  BuildContext context, {
  required String title,
  required bool withTime,
  required DateTime start,
  required DateTime? first,
  required DateTime? last,
}) async {
  if (defaultTargetPlatform != .iOS) {
    final day = await showDatePicker(
      context: context,
      helpText: title,
      initialDate: start,
      firstDate: first ?? DateTime(1900),
      lastDate: last ?? DateTime(2200),
    );
    if (day == null || !withTime || !context.mounted) return day;
    // The clock offers every hour, also those of the first day that are over.
    var note = title;
    var from = TimeOfDay.fromDateTime(start);
    while (context.mounted) {
      final time = await showTimePicker(
        context: context,
        helpText: note,
        initialTime: from,
        builder: _clock,
      );
      if (time == null) return null;
      final at = DateTime(day.year, day.month, day.day, time.hour, time.minute);
      if (first != null && at.isBefore(first)) {
        note = 'That is too early. Pick a later time.';
      } else if (last != null && at.isAfter(last)) {
        note = 'That is too late. Pick an earlier time.';
      } else {
        return at;
      }
      from = time;
    }
    return null;
  }
  var at = start;
  return openSheet(
    context,
    (context) => PickerSheet(
      title: title,
      picker: CupertinoDatePicker(
        mode: withTime ? .dateAndTime : .date,
        initialDateTime: at,
        minimumDate: first,
        maximumDate: last,
        use24hFormat: MediaQuery.alwaysUse24HourFormatOf(context),
        onDateTimeChanged: (value) => at = value,
      ),
      onDone: () => Navigator.pop(context, at),
    ),
  );
}

/// A sheet with iOS's wheels to pick a day or a time.
class const PickerSheet({
  super.key,
  required final String title,
  required final Widget picker,
  required final VoidCallback onDone,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SheetRows([
    SheetTitle(title),
    SizedBox(height: 216, child: picker),
    SheetButton('Done', onPressed: onDone),
  ]);
}

/// What ends a sheet that is filled in, at its bottom.
class const SheetButton(final String label, {super.key, required final VoidCallback onPressed})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .fromLTRB(16, 12, 16, 16),
    child: FilledButton(onPressed: onPressed, child: Text(label)),
  );
}

/// Whether the user is sure about something that cannot be undone.
/// Without an [action] there is only something to read.
Future<bool> confirm(
  BuildContext context, {
  required String title,
  required String text,
  required String? action,
  bool danger = true,
}) async =>
    await showAdaptiveDialog<bool>(
      context: context,
      builder: (context) => AlertDialog.adaptive(
        // A long name in large text can be higher than the screen.
        scrollable: true,
        title: Text(title),
        content: Text(text),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(action == null ? 'OK' : 'Cancel'),
          ),
          if (action != null)
            TextButton(
              style: danger
                  ? TextButton.styleFrom(foregroundColor: ColorScheme.of(context).error)
                  : null,
              onPressed: () => Navigator.pop(context, true),
              child: Text(action),
            ),
        ],
      ),
    ) ??
    false;

/// Says something at the bottom of the screen, in place of what was said there.
void say(BuildContext context, String text) => ScaffoldMessenger.of(context)
  ..hideCurrentSnackBar()
  ..showSnackBar(SnackBar(content: Text(text)));

/// Asks for a list and opens its screen once it is [ready], or takes too long,
/// or could not be loaded. [Waits] tells the last two apart. A second tap
/// meanwhile does nothing.
Future<void> openList(
  BuildContext context, {
  required VoidCallback load,
  required bool Function() ready,
  required WidgetBuilder builder,
}) async {
  final core = Core.read(context);
  if (core.opening) return;
  core.opening = true;
  final bool failed;
  try {
    load();
    failed = await core.refused(ready, const Duration(milliseconds: 400));
  } finally {
    core.opening = false;
  }
  if (!context.mounted) return;
  await Navigator.push(
    context,
    MaterialPageRoute<void>(
      settings: RouteSettings(arguments: _Opened(failed)),
      builder: builder,
    ),
  );
}

/// How [openList] opened a screen.
class const _Opened(final bool failed);

/// What the server could not do shows at the bottom. A screen that waits for
/// it stops waiting.
mixin Waits<T extends StatefulWidget> on State<T> {
  late final StreamSubscription<String> _failures;
  bool failed = false;

  @override
  void initState() {
    super.initState();
    _failures = Core.read(context).failures.stream.listen((_) => setState(() => failed = true));
  }

  @override
  void dispose() {
    _failures.cancel();
    super.dispose();
  }

  /// Failed, or did before this screen was there.
  bool get _gaveUp => switch (ModalRoute.settingsOf(context)?.arguments) {
    _Opened(failed: true) => true,
    _ => failed,
  };

  Widget waiting() => _gaveUp
      ? const EmptyNote('This could not be loaded. Go back and try again.')
      : const Center(child: CircularProgressIndicator.adaptive());
}

/// A value the server keeps. It changes at the touch, and back when the server
/// does not take it or does not answer.
class const Kept<T>({
  super.key,
  required final T value,
  required final ValueChanged<T> onChanged,
  required final Widget Function(T value, ValueChanged<T> change) builder,
}) extends StatefulWidget {
  @override
  State<Kept<T>> createState() => _KeptState();
}

class _KeptState<T> extends State<Kept<T>> {
  /// What was chosen, until the server has it.
  (T,)? _asked;
  Timer? _unanswered;
  late final StreamSubscription<String> _failures;

  @override
  void initState() {
    super.initState();
    _failures = Core.read(context).failures.stream.listen((_) => _goBack());
  }

  @override
  void didUpdateWidget(Kept<T> old) {
    super.didUpdateWidget(old);
    if ((widget.value,) == _asked) _settle();
  }

  @override
  void dispose() {
    _unanswered?.cancel();
    _failures.cancel();
    super.dispose();
  }

  void _settle() {
    _unanswered?.cancel();
    _asked = null;
  }

  void _goBack() => setState(_settle);

  void _change(T value) {
    widget.onChanged(value);
    _unanswered?.cancel();
    _unanswered = Timer(const Duration(seconds: 10), _goBack);
    setState(() => _asked = (value,));
  }

  @override
  Widget build(BuildContext context) => widget.builder(switch (_asked) {
    (final asked,) => asked,
    null => widget.value,
  }, _change);
}

/// A setting that is on or off.
class const Setting({
  super.key,
  required final String title,
  required final String about,
  final IconData? icon,
  required final bool value,

  /// Null when it cannot be changed now.
  required final ValueChanged<bool>? onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Kept(
    value: value,
    onChanged: (on) => onChanged?.call(on),
    builder: (value, change) => SwitchRow(
      title,
      about: about,
      icon: icon,
      value: value,
      onChanged: onChanged == null ? null : change,
    ),
  );
}

/// Something to turn on and off. The switch has 4 around it, which are part of
/// what a row keeps from its side.
class const SwitchRow(
  final String title, {
  super.key,
  final String about = '',
  final IconData? icon,

  /// It is among boxes to fill in, which have the space at the sides already.
  final bool inForm = false,
  required final bool value,

  /// Null when it cannot be changed now.
  required final ValueChanged<bool>? onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SwitchListTile.adaptive(
    contentPadding: inForm ? .zero : const .only(left: 16, right: 12),
    minTileHeight: about.isEmpty ? 52 : 60,
    value: value,
    onChanged: onChanged,
    secondary: icon == null ? null : Icon(icon, size: 20),
    title: Text(title),
    subtitle: about.isEmpty ? null : Text(about),
  );
}
