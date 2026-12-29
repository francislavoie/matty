import 'dart:math' show max;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'activity.dart';
import 'audio.dart';
import 'burn.dart';
import 'channels.dart';
import 'code.dart';
import 'conversation.dart' show mentions;
import 'core.dart';
import 'dates.dart';
import 'emoji.dart';
import 'files.dart';
import 'flag.dart';
import 'forward.dart';
import 'links.dart';
import 'lists.dart';
import 'own_links.dart';
import 'parts.dart';
import 'priority.dart';
import 'reactions.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/choices.dart' show OwnLink, newLinksIn;
import 'src/rust/api/integrations.dart' as rust show dismiss;
import 'src/rust/api/rows.dart';
import 'versions.dart';

/// One message. Holding it opens its menu.
class const Message(
  final PostRow post, {
  super.key,
  required final bool showsAuthor,

  /// Null inside a thread, where there is nothing further to open.
  required final VoidCallback? onOpenThread,

  /// Opens it ready to write in.
  required final VoidCallback? onReply,
  required final VoidCallback onEdit,
  required final VoidCallback onDelete,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    final closesPreviews = Core.watch(
      context,
      #previews,
      (core) => core.me?.display.collapsePreviews ?? false,
    );
    // Large text leaves no room for more than the name.
    final roomy = MediaQuery.textScalerOf(context).scale(16) < 24;
    final time = Moment(post.createdAt).time(context);
    final name = _author(
      context,
      Text(
        post.author,
        overflow: .ellipsis,
        style: text.bodyLarge!.copyWith(fontWeight: .w600),
      ),
    );
    final marks = [
      if (post.bot) const BotTag(),
      Text(time, style: quiet),
      if (post.burn != null && post.burn is! Burn_Concealed) BurnMark(post),
      if (post.saved)
        Icon(LucideIcons.bookmark, size: 16, color: colors.primary, semanticLabel: 'Saved'),
      if (post.pinned)
        Icon(LucideIcons.pin, size: 16, color: colors.onSurfaceVariant, semanticLabel: 'Pinned'),
    ];
    final sent = !post.sending && post.failed == null && !post.private;
    void menu() =>
        showMessageMenu(context, post, onReply: onReply, onEdit: onEdit, onDelete: onDelete);
    final message = InkWell(
      // As in Mattermost's own app.
      onTap: sent && !post.system && post.hidden == null ? onOpenThread : null,
      onLongPress: () {
        HapticFeedback.mediumImpact();
        menu();
      },
      child: Opacity(
        opacity: post.sending ? .5 : 1,
        child: Padding(
          padding: .fromLTRB(16, showsAuthor ? 12 : 2, 16, 2),
          child: Row(
            crossAxisAlignment: .start,
            spacing: 12,
            children: [
              if (post.system)
                // Nobody wrote it, so nobody's picture is next to it.
                SizedBox(
                  width: 40,
                  child: LineIcon(
                    LucideIcons.info,
                    size: 20,
                    style: text.bodyLarge!,
                    color: colors.onSurfaceVariant,
                  ),
                )
              else if (showsAuthor)
                _author(
                  context,
                  Avatar(userId: post.userId, name: post.author, webhook: post.webhook),
                )
              else
                const SizedBox(width: 40),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    if (post.replyTo case final root?)
                      Semantics(
                        container: true,
                        button: true,
                        child: InkWell(
                          onTap: onOpenThread,
                          child: Container(
                            constraints: const BoxConstraints(minHeight: 44),
                            alignment: .centerLeft,
                            child: Text.rich(
                              TextSpan(
                                children: [
                                  const TextSpan(text: 'Replied to '),
                                  if (root.bot) BotTag.span,
                                  TextSpan(
                                    text:
                                        '${root.author}: '
                                        '${root.text.isEmpty ? 'Attachment' : root.text}',
                                  ),
                                ],
                              ),
                              maxLines: 1,
                              overflow: .ellipsis,
                              style: quiet,
                            ),
                          ),
                        ),
                      ),
                    if (post.system)
                      const SizedBox()
                    else if (showsAuthor && roomy)
                      Row(
                        crossAxisAlignment: .baseline,
                        textBaseline: .alphabetic,
                        spacing: 8,
                        children: [
                          Flexible(child: name),
                          ...marks,
                        ],
                      )
                    else if (showsAuthor) ...[
                      name,
                      Wrap(spacing: 8, crossAxisAlignment: .center, children: marks),
                    ],
                    if (post.hidden case final why?)
                      InkWell(
                        onTap: () => rust.showHidden(postId: post.id),
                        child: Padding(
                          padding: const .symmetric(vertical: 8),
                          child: Text.rich(
                            TextSpan(
                              text: switch (why) {
                                .person => 'Message from someone you hid. ',
                                .word => 'Message with a muted word. ',
                              },
                              children: [
                                TextSpan(
                                  text: 'Show',
                                  style: TextStyle(color: colors.primary, fontWeight: .w600),
                                ),
                              ],
                            ),
                            style: quiet,
                          ),
                        ),
                      )
                    else if (post.burn is Burn_Concealed)
                      ConcealedMessage(post)
                    else ...[
                      if (post.autoReply) const AutoReplyTag(),
                      if (post.priority case final priority?) PriorityTag(priority),
                      if (post.aiGenerated case final by?)
                        Row(
                          spacing: 8,
                          children: [
                            Icon(LucideIcons.sparkles, size: 16, color: colors.onSurfaceVariant),
                            Expanded(
                              child: Text(
                                by.isEmpty ? 'AI-generated' : 'AI-generated, posted by @$by',
                                style: quiet,
                              ),
                            ),
                          ],
                        ),
                      DefaultTextStyle.merge(
                        style: onlyEmoji(post.blocks)
                            // Off the scale: emoji alone are a message's picture.
                            ? text.bodyLarge!.copyWith(fontSize: 36, height: 1.25)
                            : text.bodyLarge!.copyWith(
                                color: post.system ? colors.onSurfaceVariant : null,
                              ),
                        child: Folded(post),
                      ),
                      if (post.system)
                        Wrap(spacing: 8, crossAxisAlignment: .center, children: marks),
                      if (post.edited)
                        // The menu has it too, for those who cannot hit this.
                        GestureDetector(
                          excludeFromSemantics: true,
                          onTap: post.hasVersions ? () => openVersions(context, post) : null,
                          child: Padding(
                            padding: const .only(right: 24),
                            child: Text('Edited', style: quiet),
                          ),
                        ),
                      if (post.images.isNotEmpty) AttachedImages(post.images, by: post.author),
                      for (final file in post.files)
                        isAudio(file.name) ? AudioFile(file) : AttachedFile(file),
                      for (final card in post.cards) IntegrationCard(card, post: post),
                      if (post.meeting case Meeting(:final service, :final url))
                        Padding(
                          padding: const .only(top: 4),
                          child: OutlinedButton.icon(
                            onPressed: () => followLink(context, url, disguise: null),
                            icon: const Icon(LucideIcons.video, size: 20),
                            label: Text('Join $service meeting'),
                          ),
                        ),
                      if (post.preview case final preview?)
                        // A quoted message is no link to another page.
                        if (preview is! Preview_Quote && closesPreviews)
                          ClosedPreview(preview)
                        else
                          LinkPreview(preview),
                      if (post.acks case final acks?) _Acknowledgements(acks, post: post),
                      if (post.failed case final reason?)
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(
                              child: Text(
                                'Not sent. $reason',
                                style: text.bodySmall!.copyWith(color: colors.error),
                              ),
                            ),
                            TextButton(
                              onPressed: () => rust.retryMessage(postId: post.id),
                              child: const Text('Try again'),
                            ),
                          ],
                        ),
                      if (post.toAdd.isNotEmpty)
                        Row(
                          spacing: 8,
                          children: [
                            Expanded(
                              child: Text(
                                'People you add can read all of the channel’s messages.',
                                style: quiet,
                              ),
                            ),
                            TextButton(
                              onPressed: () {
                                rust.addMentioned(postId: post.id);
                                rust.dismiss(postId: post.id);
                              },
                              child: const Text('Add'),
                            ),
                          ],
                        ),
                      if (post.private)
                        SizedBox(
                          width: .infinity,
                          child: Wrap(
                            spacing: 8,
                            alignment: .spaceBetween,
                            crossAxisAlignment: .center,
                            children: [
                              Text('Only visible to you', style: quiet),
                              TextButton(
                                onPressed: () => rust.dismiss(postId: post.id),
                                child: const Text('Dismiss'),
                              ),
                            ],
                          ),
                        ),
                      // The first message of an open thread offers one, as in Slack.
                      if (post.reactions.isNotEmpty ||
                          sent && onOpenThread == null && post.rootId.isEmpty && post.canReactAnew)
                        Reactions(post),
                      if (onOpenThread case final open? when post.replies > 0)
                        _Replies(post, onTap: open),
                    ],
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
    // The eye has the name above for a message that follows another, and a
    // finger can hold it.
    return Semantics(
      container: true,
      label: switch (showsAuthor) {
        true when post.system => time,
        true => null,
        false when post.author.isEmpty => time,
        false => '${post.author}, $time',
      },
      customSemanticsActions: {const CustomSemanticsAction(label: 'Message actions'): menu},
      child: message,
    );
  }

  /// The picture or the name of who wrote it, which says more about them. A
  /// screen reader has that in the menu.
  Widget _author(BuildContext context, Widget child) => GestureDetector(
    excludeFromSemantics: true,
    onTap: switch (post) {
      PostRow(webhook: _?) => () => showWebhook(context, post),
      PostRow(system: false) => () => showAuthor(context, post),
      _ => null,
    },
    child: child,
  );
}

/// The thread under a message: who replied last, how many replies there are and
/// what is new in them.
class const _Replies(final PostRow post, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final PostRow(:replies, :repliers, :newReplies, :lastReplyAt) = post;
    final count = replies == 1 ? '1 reply' : '$replies replies';
    final last = lastReplyAt > 0 ? Moment(lastReplyAt).short(context) : '';
    final more = post.replied - repliers.length;
    const shape = RoundedSuperellipseBorder(borderRadius: .all(.circular(10)));
    final large = MediaQuery.textScalerOf(context).scale(16) >= 24;
    // Large text leaves no room for it.
    final ago = last.isEmpty || large
        ? null
        : Text(
            newReplies > 0 ? last : 'Last reply $last',
            maxLines: 1,
            overflow: .ellipsis,
            style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
          );
    // More than a count can take a second line on a narrow phone.
    final wraps = large || newReplies > 0 || post.replyMentions > 0;
    final counts = [
      Text(
        count,
        style: text.labelLarge!.copyWith(color: colors.primary, fontWeight: .w600),
      ),
      if (post.replyMentions > 0) MentionBadge(post.replyMentions),
      if (newReplies > 0)
        Text('$newReplies new', style: text.labelLarge!.copyWith(fontWeight: .w600)),
      if (wraps) ?ago,
    ];
    return Semantics(
      container: true,
      button: true,
      onTap: onTap,
      label: [
        count,
        if (newReplies > 0) '$newReplies new',
        if (post.replyMentions > 0) mentionWords(post.replyMentions),
        if (last.isNotEmpty) 'last reply $last',
      ].join(', '),
      excludeSemantics: true,
      child: Padding(
        padding: const .symmetric(vertical: 4),
        child: InkWell(
          customBorder: shape,
          onTap: onTap,
          child: Container(
            constraints: const BoxConstraints(minHeight: 44),
            padding: const .symmetric(horizontal: 12, vertical: 8),
            decoration: ShapeDecoration(
              shape: shape.copyWith(side: BorderSide(color: colors.outlineVariant)),
            ),
            child: Row(
              mainAxisSize: .min,
              spacing: 8,
              children: [
                if (repliers.isNotEmpty) _Faces(repliers, more: more),
                if (wraps)
                  Flexible(
                    child: Wrap(spacing: 8, crossAxisAlignment: .center, children: counts),
                  )
                else ...[
                  ...counts,
                  if (ago != null) Flexible(child: ago),
                ],
                Icon(LucideIcons.chevronRight, size: 16, color: colors.onSurfaceVariant),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// A few people's pictures, each a little over the one before.
class const _Faces(final List<Replier> people, {required final int more}) extends StatelessWidget {
  static const _size = 24.0;
  static const _step = 20.0;

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final faces = [
      for (final Replier(:userId, :name) in people) Avatar(userId: userId, name: name, size: _size),
      if (more > 0)
        CircleAvatar(
          radius: _size / 2,
          backgroundColor: colors.surfaceContainer,
          child: Text(
            '+${more > 99 ? 99 : more}',
            textScaler: .noScaling,
            // Off the scale: it has to fit in a picture 24 wide.
            style: TextStyle(fontSize: 10, fontWeight: .w600, color: colors.onSurfaceVariant),
          ),
        ),
    ];
    return SizedBox(
      width: _size + _step * (faces.length - 1),
      height: _size,
      child: Stack(
        clipBehavior: .none,
        children: [
          for (final (at, face) in faces.indexed)
            Positioned(
              left: at * _step - 2,
              top: -2,
              child: DecoratedBox(
                decoration: ShapeDecoration(color: colors.surface, shape: const CircleBorder()),
                child: Padding(padding: const .all(2), child: face),
              ),
            ),
        ],
      ),
    );
  }
}

/// Who wrote a message, once the phone knows them.
void showAuthor(BuildContext context, PostRow post) {
  if (rust.people(userIds: [post.userId]) case [final person]) {
    showPerson(context, person, onMention: mentions(context, person.username));
  }
}

/// Under a message that asks for it: a button to acknowledge it, and who did.
class const _Acknowledgements(final Acknowledgements acks, {required final PostRow post})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final quiet = TextTheme.of(context).bodySmall!.copyWith(color: colors.onSurfaceVariant);
    final others = acks.by.length - (acks.mine ? 1 : 0);
    final done = switch (acks.mine) {
      true when others == 0 => 'Acknowledged by you',
      true => 'Acknowledged by you and $others other${others == 1 ? '' : 's'}',
      false => 'Acknowledged by $others ${others == 1 ? 'person' : 'people'}',
    };
    final Acknowledgements(:waiting) = acks;
    final more = waiting.length - 3;
    return Column(
      crossAxisAlignment: .start,
      children: [
        // The count goes below the button only when text is large.
        Wrap(
          spacing: 12,
          crossAxisAlignment: .center,
          children: [
            if (acks.canAcknowledge)
              Padding(
                padding: const .symmetric(vertical: 4),
                child: OutlinedButton.icon(
                  onPressed: () {
                    HapticFeedback.selectionClick();
                    rust.acknowledge(postId: post.id, acknowledged: true);
                  },
                  icon: const Icon(LucideIcons.check, size: 20),
                  label: const Text('Acknowledge'),
                ),
              ),
            if (acks.by.isNotEmpty)
              Semantics(
                button: true,
                child: InkWell(
                  onTap: () => _showAcknowledgements(context, post.id, acks),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minHeight: 44),
                    child: Row(
                      mainAxisSize: .min,
                      spacing: 8,
                      children: [
                        if (acks.mine)
                          Icon(LucideIcons.circleCheck, size: 20, color: colors.primary),
                        Flexible(
                          child: Text(
                            // There is no room for more beside the button.
                            acks.canAcknowledge ? '$others acknowledged' : done,
                            semanticsLabel: done,
                            style: quiet,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
          ],
        ),
        if (waiting.isNotEmpty)
          Text(
            'Waiting for ${waiting.take(3).join(', ')}${more > 0 ? ' and $more more' : ''}',
            style: quiet,
          )
        else if (post.mine && acks.by.isEmpty)
          Text('You asked for acknowledgements. There are none yet.', style: quiet),
      ],
    );
  }
}

/// Who acknowledged a message. The user can take theirs back for a while.
Future<void> _showAcknowledgements(BuildContext context, String postId, Acknowledgements acks) {
  final people = rust.people(userIds: acks.by);
  final screen = lasting(context);
  return openSheet(
    context,
    (context) => SafeArea(
      child: Column(
        mainAxisSize: .min,
        crossAxisAlignment: .stretch,
        children: [
          const SheetTitle('Acknowledged by'),
          Flexible(
            child: ListView.builder(
              shrinkWrap: true,
              itemCount: people.length,
              itemBuilder: (_, index) => PersonTile(
                people[index],
                onTap: () {
                  Navigator.pop(context);
                  showPerson(screen, people[index]);
                },
              ),
            ),
          ),
          if (DateTime.now().millisecondsSinceEpoch < acks.undoUntil) ...[
            const Divider(),
            SheetAction(
              LucideIcons.undo2,
              'Remove your acknowledgement',
              onTap: () {
                Navigator.pop(context);
                rust.acknowledge(postId: postId, acknowledged: false);
              },
            ),
          ],
        ],
      ),
    ),
  );
}

/// Who made the integration that posted a message. Its maker did not write it,
/// so there is no way to them from here.
Future<void> showWebhook(BuildContext context, PostRow post) {
  final webhook = post.webhook!;
  return openSheet(
    context,
    (context) => SheetRows(bottom: 16, [
      ListTile(
        minTileHeight: 60,
        leading: Avatar(userId: post.userId, name: post.author, webhook: webhook, size: 40),
        title: Row(
          spacing: 8,
          children: [
            Flexible(child: Text(post.author, style: TextTheme.of(context).bodyLarge)),
            const BotTag(),
          ],
        ),
        subtitle: Text(
          webhook.madeBy.isEmpty
              ? 'An integration posted this.'
              : 'An integration made by @${webhook.madeBy} posted this.',
        ),
      ),
    ]),
  );
}

/// The pictures written into a message's text.
Iterable<ImageTile> writtenImages(List<RichBlock> blocks) => blocks.expand(
  (block) => switch (block) {
    RichBlock_Pictures(:final pictures) => pictures.map((picture) => picture.image),
    RichBlock_Quote(:final blocks) => writtenImages(blocks),
    _ => const [],
  },
);

/// A message's text.
class const Blocks(final List<RichBlock> blocks, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .start,
    spacing: 8,
    children: [for (final block in blocks) _block(context, block)],
  );

  Widget _block(BuildContext context, RichBlock block) {
    final colors = ColorScheme.of(context);
    return switch (block) {
      RichBlock_Paragraph(:final spans) => SpanText(spans),
      RichBlock_Heading(:final level, :final spans) => Semantics(
        header: true,
        child: DefaultTextStyle.merge(
          style: TextStyle(
            fontSize: switch (level) {
              1 => 22,
              2 => 20,
              3 => 18,
              _ => 16,
            },
            fontWeight: .w700,
          ),
          child: SpanText(spans),
        ),
      ),
      RichBlock_Code(:final code, :final language) => Copied(
        'Code',
        code,
        child: Semantics(
          button: true,
          label: 'Show all of the code',
          child: GestureDetector(
            onTap: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => WholeCode(code, language: language)),
            ),
            child: Container(
              width: .infinity,
              decoration: ShapeDecoration(
                color: colors.surfaceContainer,
                shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
              ),
              child: SingleChildScrollView(
                scrollDirection: .horizontal,
                padding: const .all(12),
                child: CodeText(code, language: language),
              ),
            ),
          ),
        ),
      ),
      RichBlock_Quote(:final blocks) => Container(
        padding: const .only(left: 12),
        decoration: BoxDecoration(
          border: Border(left: BorderSide(color: colors.outlineVariant, width: 3)),
        ),
        child: Blocks(blocks),
      ),
      RichBlock_ListItem(:final depth, :final marker, :final spans) => Padding(
        padding: .only(left: depth * 16),
        child: Row(
          crossAxisAlignment: .start,
          spacing: 8,
          children: [
            // Letters draw the empty box smaller than the one with a check.
            switch (marker) {
              '☑' => const _Box(LucideIcons.squareCheck, 'Done'),
              '☐' => const _Box(LucideIcons.square, 'Not done'),
              // Or the lines would not begin below each other.
              _ => Text(marker, style: const TextStyle(fontFeatures: [.tabularFigures()])),
            },
            Expanded(child: SpanText(spans)),
          ],
        ),
      ),
      RichBlock_Table(:final rows, :final sides) => SingleChildScrollView(
        scrollDirection: .horizontal,
        child: Table(
          // Long words in a cell break instead of taking the table away.
          defaultColumnWidth: const MinColumnWidth(IntrinsicColumnWidth(), FixedColumnWidth(280)),
          border: .all(color: colors.outlineVariant),
          children: [
            for (final (index, row) in rows.indexed)
              TableRow(
                children: [
                  for (final (column, cell) in row.indexed)
                    Padding(
                      padding: const .symmetric(horizontal: 12, vertical: 8),
                      child: DefaultTextStyle.merge(
                        style: TextTheme.of(context).bodyMedium!
                            .copyWith(fontWeight: index == 0 ? .w600 : null),
                        textAlign: switch (sides.elementAtOrNull(column)) {
                          .center => .center,
                          .end => .end,
                          _ => .start,
                        },
                        child: SpanText(cell),
                      ),
                    ),
                ],
              ),
          ],
        ),
      ),
      RichBlock_Pictures(:final pictures) => Wrap(
        spacing: 8,
        children: [
          for (final (index, WrittenPicture(:image, :url, :disguise)) in pictures.indexed)
            AttachedImage(
              image,
              onTap: () => url != null
                  ? followLink(context, url, disguise: disguise)
                  : openImages(context, [
                      for (final picture in pictures) picture.image,
                    ], first: index),
            ),
        ],
      ),
      RichBlock_Rule() => const Divider(height: 12),
    };
  }
}

/// The user asked for all of a long message. A list that grows upwards keeps
/// the start of it where it is.
class const Unfolding(final String postId) extends Notification;

/// A message's text. A very long one is cut short until the user asks for the
/// rest of it.
class const Folded(final PostRow post, {super.key}) extends StatelessWidget {
  static const _height = 440.0;

  /// About how tall [source] is in lines of [letters], as it is only drawn in
  /// full once it is unfolded.
  static double _lines(String source, double letters) {
    var lines = 0.0;
    var inCode = false;
    for (final line in source.split('\n')) {
      if (line.startsWith('```')) inCode = !inCode;
      // Code does not wrap.
      lines += inCode ? .85 : max(1, (line.length / letters).ceilToDouble());
    }
    return lines;
  }

  @override
  Widget build(BuildContext context) {
    final whole = Blocks(post.blocks);
    if (post.source.length < 400 && !post.source.contains('\n')) return whole;
    if (Core.watch(context, #unfolded, (core) => core.unfolded.contains(post.id))) return whole;
    final size = MediaQuery.textScalerOf(context).scale(16);
    final width = MediaQuery.sizeOf(context).width - 80;
    if (_lines(post.source, width / (size * .5)) * size * 1.3 < _height * 1.5) return whole;
    return Column(
      crossAxisAlignment: .start,
      children: [
        ShaderMask(
          blendMode: .dstIn,
          shaderCallback: (box) => const LinearGradient(
            begin: .topCenter,
            end: .bottomCenter,
            stops: [.8, 1],
            colors: [Colors.black, Colors.transparent],
          ).createShader(box),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: _height),
            child: SingleChildScrollView(
              physics: const NeverScrollableScrollPhysics(),
              child: whole,
            ),
          ),
        ),
        TextButton(
          onPressed: () {
            Unfolding(post.id).dispatch(context);
            Core.read(context).unfold(post.id);
          },
          style: TextButton.styleFrom(padding: .zero),
          child: const Text('Show more'),
        ),
      ],
    );
  }
}

final _emoji = RegExp(
  // The lint does not know Unicode properties.
  // ignore: valid_regexps
  r'(?:\p{Regional_Indicator}{2}|(?:\p{Emoji_Presentation}|\p{Emoji}(?=\ufe0f|\p{Emoji_Modifier}))'
  r'(?:\p{Emoji_Modifier}|\ufe0f|\u20e3|\u200d\p{Emoji})*)+',
  unicode: true,
);

/// Whether a message is a few emoji and nothing else, which are shown large.
bool onlyEmoji(List<RichBlock> blocks) {
  if (blocks case [RichBlock_Paragraph(:final spans)] when spans.length <= 10) {
    return spans.every(
          (span) =>
              span.customEmoji != null ||
              span.url == null && span.text.replaceAll(_emoji, '').trim().isEmpty,
        ) &&
        spans.fold(0, (length, span) => length + span.text.characters.length) <= 20;
  }
  return false;
}

/// [text] with its emoji as large as iPhone draws them. In small text it
/// draws them a quarter larger than the letters; Flutter leaves the room for
/// that and draws them small, with a hole after each.
List<TextSpan> emojiSized(String text, TextStyle style, {GestureRecognizer? recognizer}) {
  final size = style.fontSize!;
  if (defaultTargetPlatform != .iOS) {
    return [TextSpan(text: text, recognizer: recognizer)];
  }
  final large = TextStyle(
    fontFamily: emojiFont,
    fontSize: size > 17 ? null : size * 1.25,
    letterSpacing: size > 17 ? null : -2,
  );
  final spans = <TextSpan>[];
  text.splitMapJoin(
    _emoji,
    onMatch: (match) {
      // That font has no other look for them to ask for, and the mark that
      // asks would be tightened as a letter of its own.
      final text = match[0]!.replaceAll(RegExp('\ufe0f(?![\u20e3\u200d])'), '');
      spans.add(TextSpan(text: text, style: large, recognizer: recognizer));
      return '';
    },
    onNonMatch: (rest) {
      if (rest.isNotEmpty) spans.add(TextSpan(text: rest, recognizer: recognizer));
      return '';
    },
  );
  return spans;
}

/// The box of a line in a checklist.
class const _Box(final IconData icon, final String label) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Text.rich(
    WidgetSpan(
      alignment: .middle,
      child: Icon(
        icon,
        size: 16,
        color: ColorScheme.of(context).onSurfaceVariant,
        semanticLabel: label,
      ),
    ),
  );
}

/// Code in a message or a file.
const mono = TextStyle(fontFamily: 'Menlo', fontFamilyFallback: ['Roboto Mono', 'monospace']);

/// Tells a tap on a link from a hold, as a piece of text takes only one of
/// them.
class _LinkTouch(final VoidCallback? onHold) extends TapGestureRecognizer {
  late final _hold = LongPressGestureRecognizer()
    ..onLongPress = () {
      HapticFeedback.mediumImpact();
      onHold!();
    };

  @override
  void addAllowedPointer(PointerDownEvent event) {
    super.addAllowedPointer(event);
    if (onHold != null) _hold.addPointer(event);
  }

  @override
  void dispose() {
    if (onHold != null) _hold.dispose();
    super.dispose();
  }
}

/// Runs of styled text, with links to tap and custom emoji in line.
class const SpanText(
  final List<Span> spans, {
  super.key,
  final int? maxLines,

  /// Whether its links are, too.
  final bool underlined = false,
}) extends StatefulWidget {
  @override
  State<SpanText> createState() => _SpanTextState();
}

class _SpanTextState extends State<SpanText> {
  /// By address, and by the site its text names if that is another one.
  final _links = <(String, String?), _LinkTouch>{};

  @override
  void dispose() {
    for (final link in _links.values) {
      link.dispose();
    }
    super.dispose();
  }

  _LinkTouch _link(String url, Disguise? disguise) => _links.putIfAbsent(
    (url, disguise?.shown),
    () => _LinkTouch(
      // Holding a name or a channel is holding the message.
      canCopy(url) ? () => showLinkMenu(context, url, disguise: disguise) : null,
    )..onTap = () => followLink(context, url, disguise: disguise),
  );

  Uint8List? _picture(String? emoji) => emoji == null
      ? null
      : Core.watch(context, (#emoji, emoji), (core) => core.customEmoji[emoji]);

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final base = DefaultTextStyle.of(context).style;
    return Text.rich(
      // Every line the same height, with emoji or without.
      strutStyle: .fromTextStyle(base, forceStrutHeight: true),
      maxLines: widget.maxLines,
      overflow: widget.maxLines == null ? null : .ellipsis,
      TextSpan(
        children: [
          for (final span in widget.spans)
            if (_picture(span.customEmoji) case final picture?)
              WidgetSpan(
                alignment: .middle,
                child: Image.memory(
                  picture,
                  width: base.fontSize! > 20 ? base.fontSize : 20,
                  height: base.fontSize! > 20 ? base.fontSize : 20,
                  semanticLabel: span.text,
                ),
              )
            else
              TextSpan(
                // On each piece: spans do not pass a tap down.
                children: emojiSized(
                  span.text,
                  base,
                  recognizer: switch (span.url) {
                    final url? => _link(url, span.disguise),
                    null => null,
                  },
                ),
                style: (span.code ? mono : const TextStyle()).copyWith(
                  // Off the scale: letters of one width look larger than the others.
                  fontSize: span.code ? 14 : null,
                  fontWeight: span.bold ? .w700 : (span.mention ? .w600 : null),
                  fontStyle: span.italic ? .italic : null,
                  decoration: span.strike
                      ? .lineThrough
                      : (widget.underlined && span.url != null ? .underline : null),
                  color: span.mentionsMe
                      ? colors.onTertiaryContainer
                      : (span.url != null || span.mention ? colors.primary : null),
                  backgroundColor: span.mentionsMe
                      ? colors.tertiaryContainer
                      : (span.code ? colors.surfaceContainer : null),
                ),
              ),
        ],
      ),
    );
  }
}

/// Asks for a moment later today, tomorrow or another day.
Future<DateTime?> pickLater(BuildContext context, {required String title}) {
  final now = DateTime.now();
  return pickMoment(
    context,
    title: title,
    choices: [
      (now.add(const Duration(minutes: 30)), 'In 30 minutes'),
      (now.add(const Duration(hours: 1)), 'In 1 hour'),
      (now.add(const Duration(hours: 2)), 'In 2 hours'),
      (
        DateTime(now.year, now.month, now.day + 1, 9),
        'Tomorrow at ${const TimeOfDay(hour: 9, minute: 0).format(context)}',
      ),
    ],
  );
}

/// Asks when the server should remind the user of a message.
Future<void> remind(BuildContext context, String postId) async {
  final core = Core.read(context);
  final account = core.account;
  final at = await pickLater(context, title: 'Remind me');
  // Another account can open meanwhile.
  if (at == null || core.account != account) return;
  rust.remindMe(postId: postId, at: at.millisecondsSinceEpoch ~/ 1000);
  final when = Moment(at.millisecondsSinceEpoch);
  if (context.mounted) say(context, 'You will be reminded ${when.coming(context)}');
}

/// What can be done with a message.
Future<void> showMessageMenu(
  BuildContext context,
  PostRow post, {
  required VoidCallback? onReply,
  required VoidCallback onEdit,
  required VoidCallback onDelete,
}) {
  final screen = lasting(context);
  final core = Core.read(screen);
  final account = core.account;
  final sent = !post.sending && post.failed == null && !post.private;
  final newLinks = sent ? newLinksIn(postId: post.id) : const <OwnLink>[];
  final quick = sent && post.canReactAnew ? quickEmoji(core) : const <EmojiChoice>[];
  return openSheet(screen, (context) {
    final colors = ColorScheme.of(context);
    void close(VoidCallback then) {
      Navigator.pop(context);
      then();
    }

    void flag() {
      final form = rust.flagForm();
      if (form == null) return;
      Navigator.push(screen, MaterialPageRoute<void>(builder: (_) => FlagScreen(post, form)));
    }

    void copy(String text, String done) {
      Clipboard.setData(ClipboardData(text: text));
      say(screen, done);
    }

    return SheetRows([
      if (quick.isNotEmpty) ...[
        Padding(
          padding: const .fromLTRB(16, 4, 16, 12),
          child: Row(
            mainAxisAlignment: .spaceBetween,
            children: [
              for (final choice in quick)
                if (core.toned(choice) case EmojiChoice(:final name, :final emoji))
                  IconButton.filled(
                    tooltip: 'React with ${name.replaceAll('_', ' ')}',
                    style: IconButton.styleFrom(
                      backgroundColor: colors.surfaceContainer,
                      fixedSize: const .square(48),
                    ),
                    onPressed: () => close(() {
                      core.countEmoji(choice.name);
                      addReaction(post, name);
                    }),
                    icon: EmojiGlyph(name: name, emoji: emoji, size: 24),
                  ),
              IconButton.filled(
                tooltip: 'More emoji',
                style: IconButton.styleFrom(
                  backgroundColor: colors.surfaceContainer,
                  foregroundColor: colors.onSurfaceVariant,
                  fixedSize: const .square(48),
                ),
                onPressed: () => close(() => pickReaction(screen, post)),
                icon: const Icon(LucideIcons.smilePlus),
              ),
            ],
          ),
        ),
        const Divider(),
      ],
      for (final (icon, label, act) in [
        if (post.failed != null)
          (LucideIcons.rotateCw, 'Try again', () => rust.retryMessage(postId: post.id)),
        if (sent && onReply != null) (LucideIcons.reply, 'Reply in thread', onReply),
        if (sent && onReply != null && post.rootId.isEmpty && !post.system)
          (
            post.following ? LucideIcons.bellOff : LucideIcons.bell,
            '${post.following ? 'Unfollow' : 'Follow'} ${post.replies > 0 ? 'thread' : 'message'}',
            () => followThread(screen, post.id, follow: !post.following),
          ),
        if (post.reactions.isNotEmpty)
          (LucideIcons.smile, 'See who reacted', () => showReactions(screen, post)),
        if (sent) (LucideIcons.forward, 'Forward', () => forwardMessage(screen, post.id)),
        if (post.canEdit) (LucideIcons.pencil, 'Edit message', onEdit),
        if (post.moves case final what?)
          (
            LucideIcons.cornerUpRight,
            what == .thread ? 'Move thread' : 'Move to another channel',
            () => moveMessage(screen, post, what),
          ),
        if (post.hasVersions)
          (LucideIcons.history, 'View edit history', () => openVersions(screen, post)),
        if (post.canRemovePreview)
          (
            LucideIcons.unlink,
            'Remove link preview',
            () => rust.removeLinkPreview(postId: post.id),
          ),
        if (sent)
          (
            post.saved ? LucideIcons.bookmarkMinus : LucideIcons.bookmark,
            post.saved ? 'Remove from saved' : 'Save message',
            () => rust.setSaved(postId: post.id, saved: !post.saved),
          ),
        if (sent) (LucideIcons.mail, 'Mark as unread', () => rust.markUnread(postId: post.id)),
        // The server sends the reminder.
        if (sent && Core.read(screen).accounts.current != null)
          (LucideIcons.alarmClock, 'Remind me', () => remind(screen, post.id)),
        if (post.source.isNotEmpty)
          (LucideIcons.copy, 'Copy text', () => copy(post.source, 'Text copied')),
        if (sent)
          (LucideIcons.link, 'Copy link', () => copy(rust.linkTo(postId: post.id), 'Link copied')),
        if (newLinks.isNotEmpty)
          (LucideIcons.link2, 'Add to my links', () => keepOneOf(screen, account, newLinks)),
        if (sent && post.canPin)
          (
            post.pinned ? LucideIcons.pinOff : LucideIcons.pin,
            post.pinned ? 'Unpin from channel' : 'Pin to channel',
            () => rust.setPinned(postId: post.id, pinned: !post.pinned),
          ),
        if (post.webhook == null && !post.mine && !post.system && !post.private)
          (LucideIcons.user, 'View profile', () => showAuthor(screen, post)),
        if (post.webhook != null)
          (LucideIcons.webhook, 'About this integration', () => showWebhook(screen, post)),
        if (post.private) (LucideIcons.x, 'Dismiss', () => rust.dismiss(postId: post.id)),
        if (post.burn is Burn_Revealed)
          (LucideIcons.flame, 'Delete for me now', () => burnNow(screen, post)),
        if (post.canDelete) (LucideIcons.trash2, 'Delete message', onDelete),
        if (post.canFlag) (LucideIcons.triangleAlert, 'Quarantine for Review', flag),
      ])
        SheetAction(icon, label, danger: act == onDelete || act == flag, onTap: () => close(act)),
    ]);
  });
}
