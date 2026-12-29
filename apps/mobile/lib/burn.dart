import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'parts.dart';
import 'src/rust/api/burn.dart' as rust;
import 'src/rust/api/rows.dart';
import 'theme.dart';

/// "10 minutes", or "1 hour 30 minutes".
String _length(int seconds) {
  final minutes = seconds ~/ 60;
  return [
    if (minutes >= 60) minutes < 120 ? '1 hour' : '${minutes ~/ 60} hours',
    if (minutes % 60 case final rest when rest > 0) rest == 1 ? '1 minute' : '$rest minutes',
    if (minutes == 0) 'less than a minute',
  ].join(' ');
}

/// Above the message being written in a channel: it is deleted once it is
/// read, to take that off.
class const ChosenBurn(final String channelId, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final color = ColorScheme.of(context).error;
    final after = rust.burnsAfter(channelId: channelId);
    return Row(
      spacing: 8,
      children: [
        Padding(
          padding: const .only(left: besideButton),
          child: Icon(LucideIcons.flame, size: 16, color: color),
        ),
        Expanded(
          child: Text(
            after == null ? 'Burn-on-read' : 'Deleted ${_length(after)} after it is read',
            maxLines: 2,
            overflow: .ellipsis,
            style: TextTheme.of(context).bodySmall!.copyWith(fontWeight: .w600, color: color),
          ),
        ),
        IconButton(
          tooltip: 'Turn off burn-on-read',
          onPressed: () => Core.read(context).burn(channelId, false),
          icon: Icon(LucideIcons.x, size: 20, color: ColorScheme.of(context).onSurfaceVariant),
        ),
      ],
    );
  }
}

/// In place of a message that is deleted once it is read, until the user opens
/// it.
class const ConcealedMessage(final PostRow post, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final after = rust.burnsAfter(channelId: post.channelId);
    return Container(
      // As a file's card under a message.
      margin: const .only(top: 8, bottom: 4),
      padding: const .all(12),
      decoration: BoxDecoration(
        border: .all(color: colors.outlineVariant),
        borderRadius: .circular(10),
      ),
      child: Column(
        crossAxisAlignment: .start,
        spacing: 8,
        children: [
          Row(
            spacing: 8,
            children: [
              Icon(LucideIcons.flame, size: 20, color: colors.onSurfaceVariant),
              Expanded(
                child: Text(
                  'Burn-on-read message',
                  style: text.bodyLarge!.copyWith(fontWeight: .w600),
                ),
              ),
            ],
          ),
          Text(
            after == null
                ? 'It is deleted some time after you view it.'
                : 'It is deleted ${_length(after)} after you view it.',
            style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
          ),
          OutlinedButton(
            onPressed: () => rust.revealMessage(postId: post.id),
            child: const Text('View message'),
          ),
        ],
      ),
    );
  }
}

/// Next to the name on a message that is deleted once it is read: how long the
/// user has it for, or only a flame on their own. Touching it deletes it now.
class const BurnMark(final PostRow post, {super.key}) extends StatefulWidget {
  @override
  State<BurnMark> createState() => _BurnMarkState();
}

class _BurnMarkState extends State<BurnMark> {
  Timer? _ticks;

  int? get _expireAt => switch (widget.post.burn) {
    Burn_Revealed(:final expireAt) => expireAt,
    _ => null,
  };

  @override
  void initState() {
    super.initState();
    _count();
  }

  @override
  void didUpdateWidget(BurnMark oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.post.id != widget.post.id || oldWidget.post.burn != widget.post.burn) _count();
  }

  void _count() {
    _ticks?.cancel();
    if (_expireAt == null) return;
    _ticks = .periodic(const Duration(seconds: 1), (_) => _tick());
    scheduleMicrotask(_tick);
  }

  void _tick() {
    if (!mounted) return;
    if ((_expireAt ?? 0) > DateTime.now().millisecondsSinceEpoch) return setState(() {});
    _ticks?.cancel();
    if (_expireAt != null) unawaited(rust.forgetMessage(postId: widget.post.id));
  }

  @override
  void dispose() {
    _ticks?.cancel();
    super.dispose();
  }

  /// "4:05", or "1:02:03" from an hour.
  static String _clock(int expireAt) {
    final left = expireAt - DateTime.now().millisecondsSinceEpoch;
    final seconds = left <= 0 ? 0 : (left / 1000).ceil();
    String two(int number) => '$number'.padLeft(2, '0');
    return seconds < 3600
        ? '${seconds ~/ 60}:${two(seconds % 60)}'
        : '${seconds ~/ 3600}:${two(seconds ~/ 60 % 60)}:${two(seconds % 60)}';
  }

  @override
  Widget build(BuildContext context) {
    final color = ColorScheme.of(context).error;
    final post = widget.post;
    return GestureDetector(
      // The menu deletes it too.
      excludeFromSemantics: true,
      behavior: .opaque,
      onTap: post.sending || post.failed != null ? null : () => burnNow(context, post),
      child: Row(
        mainAxisSize: .min,
        spacing: 4,
        children: [
          Icon(LucideIcons.flame, size: 16, color: color, semanticLabel: 'Burn-on-read'),
          // Also without words, it lines the flame up with the time.
          Text(
            _expireAt == null ? '' : _clock(_expireAt!),
            style: TextTheme.of(context).bodySmall!
                .copyWith(color: color, fontFeatures: const [.tabularFigures()]),
          ),
        ],
      ),
    );
  }
}

/// Deletes a message that is deleted once it is read, before its time.
Future<void> burnNow(BuildContext context, PostRow post) async {
  final sure = await confirm(
    context,
    title: 'Delete message now?',
    text: post.mine
        ? 'It is deleted for everyone right away. This can’t be undone.'
        : 'It is deleted for you right away. This can’t be undone.',
    action: 'Delete',
  );
  if (sure) await rust.burnMessage(postId: post.id);
}
