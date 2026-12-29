import 'dart:async';

import 'package:flutter/services.dart' show PlatformException;
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'accounts.dart';
import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'files.dart';
import 'groups.dart';
import 'lists.dart';
import 'message.dart';
import 'parts.dart';
import 'servers.dart';
import 'sign_in.dart';
import 'src/rust/api/account.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';
import 'teams.dart';

/// Whether [url] is an address to use elsewhere, and not a name in Matty.
bool canCopy(String url) => url.startsWith(RegExp('(https?|mailto|tel):', caseSensitive: false));

/// What can be done with a link in a message.
Future<void> showLinkMenu(BuildContext context, String url, {required Disguise? disguise}) {
  final screen = lasting(context);
  final (shown, what) = switch (url.split(':')) {
    [final kind, final rest] when kind.toLowerCase() == 'mailto' => (
      rest.split('?').first,
      'Email address',
    ),
    [final kind, final rest] when kind.toLowerCase() == 'tel' => (rest, 'Phone number'),
    _ => (url, 'Link'),
  };
  return showActions(screen, what, about: shown, [
    (
      LucideIcons.externalLink,
      'Open',
      () => unawaited(followLink(screen, url, disguise: disguise)),
    ),
    copyAction(screen, what, shown),
  ]);
}

/// Goes where a link leads: to a message, a channel or a person here or on
/// another server the user has, or else to the browser. Asks first when its
/// text names another site.
Future<void> followLink(
  BuildContext context,
  String url, {
  required Disguise? disguise,
  bool elsewhere = true,
}) async {
  if (disguise case Disguise(:final shown, :final real)) {
    final sure = await confirm(
      context,
      title: 'Open this link?',
      text: 'The link reads $shown but goes to $real. Open it only if you trust where it goes.',
      action: 'Open anyway',
      danger: false,
    );
    if (!sure || !context.mounted) return;
  }
  switch (rust.followLink(url: url)) {
    case LinkStep_Nothing():
      break;
    case LinkStep_Outside(:final ask):
      final core = Core.read(context);
      final accounts = core.accounts;
      for (final account in accounts.all) {
        if (elsewhere &&
            account != accounts.current &&
            opensOn(url: url, account: account.account)) {
          return _followOn(Navigator.of(context), account, url);
        }
      }
      if (ask) {
        final sure = await confirm(
          context,
          title: 'Open this in another app?',
          text:
              '$url opens in an app on this phone. Open it only if you trust where it comes from.',
          action: 'Open anyway',
          danger: false,
        );
        if (!sure) return;
      }
      if (Uri.tryParse(url) case final uri?) {
        final opened = await launchUrl(
          uri,
          mode: .externalApplication,
        ).onError<PlatformException>((_, _) => false);
        if (!opened) core.failures.add('Your phone has no app that opens this link.');
      }
    case LinkStep_Team(:final teamId, :final threads):
      final core = Core.read(context);
      final navigator = Navigator.of(context)..popUntil((route) => route.isFirst);
      if (teamId != core.teamId) core.showTeam(teamId);
      core.showTab(0);
      if (threads) {
        await navigator.push(MaterialPageRoute<void>(builder: (_) => const ThreadsScreen()));
      }
    case LinkStep_Invite():
      await Navigator.push(
        context,
        MaterialPageRoute<void>(builder: (_) => JoinByLinkScreen(link: url)),
      );
    case LinkStep_Search(:final terms):
      await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => SearchScreen(terms)));
    case LinkStep_Group(:final group):
      await openGroup(context, group);
    case LinkStep_Wait():
      final core = Core.read(context);
      final workspace = core.workspace;
      LinkPlace? place;
      final linked = core.linked.stream.listen((event) {
        if (event.url == url) place = event.place;
        core.look();
      });
      await core.until(() => place != null, const Duration(seconds: 10));
      await linked.cancel();
      if (core.workspace == workspace && context.mounted) await _go(context, place);
  }
}

/// Follows a link another app opened. Anyone can have made it, so it only goes
/// to what the user can see anyway, or asks before it adds a server or joins a
/// team.
Future<void> followFromOutside(NavigatorState navigator, String link) async {
  final core = Core.read(navigator.context);
  await core.until(() => core.stage != .starting, const Duration(seconds: 15));
  if (core.stage == .starting || !navigator.mounted) return;
  final current = core.accounts.current;
  final accounts = [?current, ...core.accounts.all.where((account) => account != current)];
  switch (arrive(link: link, accounts: [for (final other in accounts) other.account])) {
    case Arrival_Nothing():
      break;
    case Arrival_Elsewhere(:final address):
      await navigator.push(
        MaterialPageRoute<void>(
          builder: (_) => ServerScreen(address: address, adding: core.accounts.all.isNotEmpty),
        ),
      );
    case Arrival_Inside(:final account, :final url):
      // The screen to sign in to it again is there already.
      if (core.stage == .signedOut && accounts[account] == current) return;
      await _followOn(navigator, accounts[account], url);
  }
}

/// Shows another account and follows the link there, once its teams are known.
Future<void> _followOn(NavigatorState navigator, SavedAccount account, String url) async {
  final core = Core.read(navigator.context);
  if (!account.expired) navigator.popUntil((route) => route.isFirst);
  await openServer(navigator.context, account);
  bool left() => core.accounts.open != account.key;
  if (left()) return;
  await core.until(() => core.teams.isNotEmpty || left(), const Duration(seconds: 15));
  if (left() || !navigator.mounted) return;
  if (core.teams.isEmpty) return _go(navigator.context, null);
  await followLink(navigator.context, url, disguise: null, elsewhere: false);
}

Future<void> _go(BuildContext context, LinkPlace? place) async {
  final core = Core.read(context);
  switch (place) {
    case null:
      core.failures.add('The server did not answer. Try again.');
    case LinkPlace_Nowhere(:final reason):
      core.failures.add(reason);
    case LinkPlace_Person(:final person):
      await showPerson(context, person);
    case LinkPlace_Channel(:final channel, :final postId):
      await openConversation(context, channel, showing: postId);
    case LinkPlace_Join(:final channel, :final postId):
      final sure = await confirm(
        context,
        title: 'Join ${channel.name}?',
        text: 'You are not in this channel yet.',
        action: 'Join',
        danger: false,
      );
      if (!sure) return;
      ChannelRow? joined;
      final opened = core.opened.stream.listen((row) {
        if (row.id == channel.id) joined = row;
        core.look();
      });
      await rust.joinChannel(channelId: channel.id);
      await core.until(() => joined != null, const Duration(seconds: 10));
      await opened.cancel();
      if (joined case final joined? when context.mounted) {
        await openConversation(context, joined, showing: postId);
      }
  }
}

/// A [LinkPreview] that waits for a tap to open.
class const ClosedPreview(final Preview preview, {super.key}) extends StatefulWidget {
  @override
  State<ClosedPreview> createState() => _ClosedPreviewState();
}

class _ClosedPreviewState extends State<ClosedPreview> {
  bool _open = false;

  @override
  Widget build(BuildContext context) {
    final color = ColorScheme.of(context).primary;
    return Column(
      crossAxisAlignment: .start,
      children: [
        Semantics(
          container: true,
          button: true,
          expanded: _open,
          child: InkWell(
            onTap: () => setState(() => _open = !_open),
            child: ConstrainedBox(
              constraints: const BoxConstraints(minHeight: 44),
              child: Row(
                mainAxisSize: .min,
                spacing: 4,
                children: [
                  Text(
                    _open ? 'Hide preview' : 'Show preview',
                    style: TextTheme.of(context).labelLarge!.copyWith(color: color),
                  ),
                  Icon(
                    _open ? LucideIcons.chevronDown : LucideIcons.chevronRight,
                    size: 16,
                    color: color,
                  ),
                ],
              ),
            ),
          ),
        ),
        if (_open) LinkPreview(widget.preview),
      ],
    );
  }
}

/// What a message's first link leads to, under its text.
class const LinkPreview(final Preview preview, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => switch (preview) {
    Preview_Picture(:final image) => AttachedImage(
      image,
      onTap: () => openImages(context, [image]),
    ),
    final Preview_Page page => _page(context, page),
    final Preview_Quote quote => _quote(context, quote),
  };

  Widget _page(BuildContext context, Preview_Page page) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final image = page.image;
    final picture = image == null
        ? null
        : switch (Core.watch(context, #image, (core) => core.image(image))) {
            null => null,
            final bytes => Image(
              image: inMessage(bytes),
              fit: .cover,
              excludeFromSemantics: true,
              errorBuilder: (_, _, _) => const SizedBox.shrink(),
            ),
          };
    // A logo stays small, beside the text.
    final isWide = image != null && image.width >= 300 && image.width >= image.height * 1.3;
    return _Box(
      isLink: true,
      onTap: () => followLink(context, page.url, disguise: page.disguise),
      child: Column(
        crossAxisAlignment: .stretch,
        children: [
          Padding(
            padding: const .all(12),
            child: Row(
              crossAxisAlignment: .start,
              spacing: 12,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    spacing: 4,
                    children: [
                      if (page.site.isNotEmpty)
                        Text(
                          page.site,
                          maxLines: 1,
                          overflow: .ellipsis,
                          style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                        ),
                      Text(
                        page.title,
                        maxLines: 2,
                        overflow: .ellipsis,
                        style: text.labelLarge!.copyWith(color: colors.primary),
                      ),
                      if (page.text.isNotEmpty)
                        Text(page.text, maxLines: 3, overflow: .ellipsis, style: text.bodyMedium),
                    ],
                  ),
                ),
                if (image != null && !isWide)
                  ClipRSuperellipse(
                    borderRadius: const .all(.circular(8)),
                    child: ColoredBox(
                      color: colors.surfaceContainer,
                      child: SizedBox.square(dimension: 56, child: picture),
                    ),
                  ),
              ],
            ),
          ),
          if (isWide)
            AspectRatio(
              aspectRatio: (image.width / image.height).clamp(1.6, 4),
              child: ColoredBox(color: colors.surfaceContainer, child: picture),
            ),
        ],
      ),
    );
  }

  Widget _quote(BuildContext context, Preview_Quote quote) {
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: ColorScheme.of(context).onSurfaceVariant);
    final time = Moment(quote.at).short(context);
    return _Box(
      isLink: false,
      onTap: () => followLink(context, quote.url, disguise: null),
      child: Padding(
        padding: const .all(12),
        child: Column(
          crossAxisAlignment: .start,
          spacing: 4,
          children: [
            Row(
              spacing: 8,
              children: [
                Flexible(
                  child: Text(
                    quote.author.isEmpty ? 'Someone' : quote.author,
                    maxLines: 1,
                    overflow: .ellipsis,
                    style: text.labelLarge,
                  ),
                ),
                if (quote.bot) const BotTag(),
              ],
            ),
            if (quote.spans.isNotEmpty)
              DefaultTextStyle.merge(
                style: text.bodyMedium,
                child: SpanText(quote.spans, maxLines: 5),
              ),
            if (quote.files > 0) Text(quote.files == 1 ? '1 file' : '${quote.files} files'),
            Text(quote.channel.isEmpty ? time : '${quote.channel} · $time', style: quiet),
          ],
        ),
      ),
    );
  }
}

class const _Box({
  required final bool isLink,
  required final VoidCallback onTap,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Padding(
    padding: const .only(top: 8, bottom: 4),
    child: ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 420),
      child: Semantics(
        container: true,
        link: isLink,
        button: !isLink,
        child: Material(
          type: .transparency,
          clipBehavior: .antiAlias,
          shape: RoundedSuperellipseBorder(
            side: BorderSide(color: ColorScheme.of(context).outlineVariant),
            borderRadius: const .all(.circular(10)),
          ),
          child: InkWell(onTap: onTap, child: child),
        ),
      ),
    ),
  );
}
