// What is read, unread and loaded page by page.

import 'dart:async';
import 'dart:io';

import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/conversation.dart';
import 'package:matty/activity.dart';
import 'package:matty/home.dart';
import 'package:matty/lists.dart';
import 'package:matty/parts.dart';
import 'package:matty/message.dart';
import 'package:matty/src/rust/api/actions.dart' as rust;
import 'package:matty/src/rust/api/rows.dart';
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import 'support.dart';

Future<void> openDisplay(WidgetTester tester) async {
  await tester.tap(find.text('You'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('Display'));
  await tester.pumpAndSettle();
}

void main() {
  setUpAll(loadRust);

  testWidgets('what is new in a thread fits on a small phone', (tester) async {
    await begin(tester);
    await enter(tester);
    // As narrow as a small phone, with text of the usual size.
    tester.view.physicalSize = const Size(320, 860);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Message Design'));
    server.say('cyd', 'design', 'What do we need?');
    final root = server.last;
    server.followed = root;
    server.say('bea', 'design', '@ada, a list', root: root);
    await waitFor(tester, () => shows('1 reply'));
    server.follow(root, unread: 12, mentions: 2);
    await waitFor(tester, () => shows('12 new'));
    expect(tester.takeException(), isNull);
    await stop(tester);
  });

  testWidgets('what arrives in the conversation on screen is read', (tester) async {
    await begin(tester);
    server.say('cyd', 'design', 'What do we need?');
    final root = server.last;
    server.say('bea', 'design', 'A list', root: root);
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => server.read.isNotEmpty && shows('Message Design'));
    ChannelRow design() =>
        core.sections.expand((section) => section.channels).firstWhere((row) => row.id == 'design');
    int views() => server.read.where((id) => id == 'design').length;
    Future<void> say(String text) async {
      server.say('bea', 'design', text);
      await waitFor(tester, () => find.text(text, findRichText: true).evaluate().isNotEmpty);
    }

    /// Time for a request that should not come.
    Future<void> wait() async {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
      await tester.pumpAndSettle();
    }

    final before = views();
    await say('Still there?');
    await waitFor(tester, () => views() > before && !design().unread);

    // One Ada does not follow is not read. One she does is, also when the list
    // of threads does not have it.
    await tester.tap(find.textContaining('1 reply'));
    await waitFor(tester, () => shows('Thread'));
    await wait();
    expect(server.read, isNot(contains(root)));
    await tester.pageBack();
    await tester.pumpAndSettle();
    server.followed = root;
    await tester.tap(find.textContaining('1 reply'));
    await waitFor(tester, () => server.read.contains(root));
    expect(core.unreadThreads, 0);
    server.read.remove(root);

    // Nor is the channel under it, while new replies are.
    final covered = views();
    server.say('bea', 'design', 'And a budget', root: root);
    server.follow(root, unread: 1);
    await waitFor(
      tester,
      () => server.read.contains(root) && core.activity.any((row) => row.rootId == root),
    );
    await waitFor(tester, () => core.unreadThreads == 0);
    server.say('bea', 'design', 'Below the thread');
    await wait();
    expect((views(), design().unread), (covered, true));
    await tester.pageBack();
    await waitFor(tester, () => views() > covered && !design().unread);

    // What another device marks unread stays so until there is more to read. A
    // reply in a thread is not here.
    final elsewhere = views();
    server.markUnread('design');
    await waitFor(tester, () => design().unread);
    server.say('bea', 'design', 'And another', root: root);
    await wait();
    expect((views(), design().unread), (elsewhere, true));
    await say('Something new');
    await waitFor(tester, () => views() > elsewhere && !design().unread);

    // What the user marks unread stays so while they are there.
    final marked = views();
    await tester.runAsync(() => rust.markUnread(postId: root));
    await say('One more');
    await wait();
    expect((views(), design().unread), (marked, true));
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Message Design') && !design().unread);

    // Nor is anything while the app is hidden, but once it is back.
    void to(List<AppLifecycleState> states) =>
        states.forEach(tester.binding.handleAppLifecycleStateChanged);
    to([.inactive, .hidden, .paused]);
    final hidden = views();
    server.say('bea', 'design', 'Hello?');
    await wait();
    expect((views(), design().unread), (hidden, true));
    to([.hidden, .inactive, .resumed]);
    await waitFor(tester, () => views() > hidden && !design().unread);
    await stop(tester);
  });

  testWidgets('a long thread loads as it is read', (tester) async {
    await begin(tester);
    final start = DateTime.now().subtract(const Duration(hours: 4));
    server.say('bea', 'design', 'What do we need?', at: start);
    final root = server.last;
    for (var n = 1; n <= 120; n++) {
      server.say(
        'cyd',
        'design',
        'Item $n',
        root: root,
        at: start.add(Duration(minutes: n)),
      );
    }
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.textContaining('120 replies').evaluate().isNotEmpty);
    await tester.tap(find.textContaining('120 replies'));
    await waitFor(tester, () => shows('Thread') && core.olderReplies.containsKey(root));
    expect(core.threads[root], hasLength(51));

    Future<void> up(bool Function() done) async {
      for (var tries = 0; tries < 60 && !done(); tries++) {
        await tester.drag(find.byType(Scrollable).first, const Offset(0, 500));
        await tester.pump(const Duration(milliseconds: 50));
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      }
      expect(done(), isTrue);
    }

    server.refusesReplies = true;
    await up(() => shows('Couldn’t load more. Try again'));
    expect(shows('120 replies'), isTrue, reason: 'not only those that are here');
    server.refusesReplies = false;
    await tester.tap(find.text('Couldn’t load more. Try again'));
    await up(() => shows('Item 1') && shows('What do we need?'));
    expect(core.threads[root], hasLength(121));
    expect(find.byType(MoreRow), findsNothing);
    await stop(tester);
  });

  testWidgets('without collapsed threads a reply in the channel opens its thread', (tester) async {
    await begin(tester);
    server
      ..threadsHere = 'disabled'
      ..say('bea', 'design', 'What do we need?');
    final root = server.last;
    server.say('cyd', 'design', 'Paint', root: root);
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);
    await tester.longPress(find.text('Paint'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Reply in thread'));
    await waitFor(tester, () => shows('Thread') && shows('What do we need?'));
    expect(core.threads[root], hasLength(2));
    await stop(tester);
  });

  testWidgets('a thread whose first message is gone says so', (tester) async {
    await begin(tester);
    await enter(tester);
    final design = core.sections
        .expand((section) => section.channels)
        .firstWhere((channel) => channel.id == 'design');
    unawaited(openConversation(tester.element(find.byType(Shell)), design, rootId: 'gone'));
    await waitFor(
      tester,
      () => find.textContaining('deleted', findRichText: true).evaluate().isNotEmpty,
    );
    expect(find.byType(Composer), findsNothing);
    expect(shows('You can no longer reply to this thread.'), isTrue);
    await stop(tester);
  });

  testWidgets('a thread says that it could not be loaded', (tester) async {
    await begin(tester);
    await enter(tester);
    final design = core.sections
        .expand((section) => section.channels)
        .firstWhere((channel) => channel.id == 'design');
    server.refusesReplies = true;
    Future<void> open() =>
        openConversation(tester.element(find.byType(Shell)), design, rootId: 'post3');
    unawaited(open());
    await waitFor(tester, () => shows('This could not be loaded. Go back and try again.'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    server.refusesReplies = false;
    unawaited(open());
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await stop(tester);
  });

  testWidgets('older messages load after a page of them failed', (tester) async {
    await begin(tester);
    await enter(tester, 'Hiring');
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    var failed = 0;
    final failures = core.notShown.stream.listen((_) => failed++);
    Future<void> up(bool Function() done) async {
      for (var tries = 0; tries < 60 && !done(); tries++) {
        await tester.drag(find.byType(Scrollable).first, const Offset(0, 500));
        await tester.pump(const Duration(milliseconds: 50));
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await tester.pump();
      }
      expect(done(), isTrue);
    }

    server.refusesPages = true;
    final had = core.channels['hiring']!.length;
    await up(() => failed > 0);
    // It waits to be scrolled again.
    await tester.pump();
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 200)));
    await tester.pump();
    expect(failed, 1);
    server.refusesPages = false;
    await up(() => core.channels['hiring']!.length > had);
    unawaited(failures.cancel());
    await stop(tester);
  });

  testWidgets('what is read stays as it is when messages come', (tester) async {
    await begin(tester);
    await enter(tester, 'Hiring');
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    Finder message(String text) => find.textContaining(text, findRichText: true);
    Future<void> say(String text) async {
      final had = core.channels['hiring']!.last.id;
      server.say('bea', 'hiring', text);
      await waitFor(tester, () => core.channels['hiring']!.last.id != had);
    }

    await say('```\n${'wide ' * 40}\n```');
    ScrollPosition code() =>
        Scrollable.of(tester.element(find.textContaining('wide wide'))).position;
    code().jumpTo(120);
    await say('One more');
    expect(message('One more'), findsOneWidget);
    expect(code().pixels, 120, reason: 'a code block stays where it was scrolled to');

    await tester.drag(find.byType(Scrollable).first, const Offset(0, 700));
    await tester.pumpAndSettle();
    final reading = message('Note 190');
    final place = tester.getTopLeft(reading);
    await say('Said ${'while they read further up ' * 9}');
    await say('And this');
    expect(tester.getTopLeft(reading), place);
    expect(find.byTooltip('Newest messages'), findsNothing);
    // Back at the newest, the next one shows. So does one's own from anywhere.
    for (var tries = 0; tries < 6; tries++) {
      await tester.drag(find.byType(Scrollable).first, const Offset(0, -500));
      await tester.pumpAndSettle();
    }
    expect(message('And this'), findsOneWidget);
    await say('Right here');
    expect(message('Right here'), findsOneWidget);
    await tester.drag(find.byType(Scrollable).first, const Offset(0, 700));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'My answer');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => core.channels['hiring']!.last.source == 'My answer');
    expect(message('My answer'), findsWidgets);
    await stop(tester);
  });

  testWidgets('far up in a long channel there is a way back', (tester) async {
    await begin(tester);
    for (var n = 1; n <= 700; n++) {
      server.say('bea', 'town', 'Line $n.', at: DateTime(2026, 12, 2, 9, n));
    }
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    final lines = find.textContaining(RegExp(r'^Line \d+\.$'), findRichText: true);
    // The lowest line in the list, by where the list has it: the stretch at
    // the end of a list on Android moves what is drawn, and not this.
    int line() {
      final list = tester.renderObject<RenderBox>(
        find
            .descendant(
              of: find.byType(Scrollable).first,
              matching: find.byElementPredicate((part) => part.renderObject is RenderViewportBase),
            )
            .first,
      );
      final shown =
          [
              for (final found in lines.evaluate())
                if (found.renderObject case final RenderBox box)
                  (box.localToGlobal(Offset.zero, ancestor: list).dy, found.widget as RichText),
            ].where((row) => row.$1 >= 0 && row.$1 < list.size.height).toList()
            ..sort((a, b) => a.$1.compareTo(b.$1));
      return int.parse(RegExp(r'\d+').firstMatch(shown.last.$2.text.toPlainText())![0]!);
    }

    Future<void> scroll(double by, bool Function() done) async {
      for (var tries = 0; tries < 200 && !done(); tries++) {
        await tester.drag(find.byType(Scrollable).first, Offset(0, by));
        await tester.pump(const Duration(milliseconds: 50));
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 10)));
        if (done()) break;
        await tester.pump();
      }
      expect(done(), isTrue);
    }

    await scroll(1500, () => core.away.contains('town'));
    final before = line();
    await waitFor(tester, () => true);
    expect((line() - before).abs(), lessThan(2), reason: 'the same is on screen');
    expect(core.channels['town']!.length, 600, reason: 'and no more of it loads');
    await scroll(-1500, () => core.away.isEmpty);
    expect(core.channels['town']!.last.source, 'Line 700.');
    await stop(tester);
  });

  testWidgets('older threads load at the end of the list', (tester) async {
    await begin(tester);
    server
      ..follows = 40
      ..refusesOlder = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.olderThreads);
    await tester.tap(find.text('Threads'));
    await tester.pumpAndSettle();
    await tester.scrollUntilVisible(find.byType(MoreRow), 300);
    await waitFor(tester, () => shows('Couldn’t load more. Try again'));
    server.refusesOlder = false;
    await tester.tap(find.text('Couldn’t load more. Try again'));
    await waitFor(tester, () => core.activity.length == 40);
    await waitFor(tester, () => !core.olderThreads);
    await tester.scrollUntilVisible(
      find.textContaining('Thread number 39', findRichText: true),
      300,
    );
    expect(find.byType(MoreRow), findsNothing);
    await stop(tester);
  });

  testWidgets('others joining is hidden, and older messages still come', (tester) async {
    await begin(tester);
    server.preferences[('advanced_settings', 'join_leave')] = 'false';
    // More than a page of them, above which there are messages.
    for (var minute = 0; minute < 90; minute++) {
      server.join('cyd', 'design', at: DateTime(2026, 12, 3, 9, minute));
    }
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('The new icons are ready for a look.'));
    expect(find.textContaining('joined the channel', findRichText: true), findsNothing);
    server.prefer('advanced_settings', 'join_leave', 'true');
    await waitFor(
      tester,
      () => find.textContaining('joined the channel', findRichText: true).evaluate().isNotEmpty,
    );
    await stop(tester);
  });

  testWidgets('replies show in the channel without collapsed threads', (tester) async {
    await begin(tester);
    server.say('bea', 'design', 'Which day suits you?', at: DateTime(2026, 12, 2, 9));
    final root = server.last;
    server
      ..say('cyd', 'design', 'Something else.', at: DateTime(2026, 12, 2, 10))
      ..say('cyd', 'design', 'Monday, please.', root: root, at: DateTime(2026, 12, 2, 11));
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);
    expect(shows('Something else.'), isTrue);
    expect(find.text('Monday, please.'), findsNothing);
    await tester.pageBack();
    await tester.pumpAndSettle();

    await openDisplay(tester);
    await tester.tap(find.text('Collapsed reply threads'));
    await waitFor(
      tester,
      () => server.preferences[('display_settings', 'collapsed_reply_threads')] == 'off',
    );
    await tester.pageBack();
    await tester.pumpAndSettle();
    // Activity has only mentions now.
    await tester.tap(find.text('Activity'));
    await tester.pumpAndSettle();
    expect(find.text('Threads'), findsNothing);
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    expect(find.text('Threads'), findsNothing);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);
    expect(shows('Monday, please.'), isTrue);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Replied to Bea Ortiz: Which day suits you?'));
    await waitFor(tester, () => shows('Thread') && shows('1 reply'));
    expect(core.places.value.last.root, root);
    await stop(tester);
  });

  testWidgets('unread channels are grouped at the top of Home', (tester) async {
    await begin(tester);
    await enter(tester);
    expect(find.text('Unreads'), findsNothing);
    server.say('bea', 'design', 'Have a look?');
    await waitFor(
      tester,
      () => core.sections.any((s) => s.channels.any((c) => c.id == 'design' && c.unread)),
    );
    await openDisplay(tester);
    await reveal(tester, 'Group unread channels');
    await tester.tap(find.text('Group unread channels'));
    await waitFor(
      tester,
      () => server.preferences[('sidebar_settings', 'show_unread_section')] == 'true',
    );
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Home'));
    await waitFor(tester, () => shows('Unreads'));
    await tester.pumpAndSettle();
    expect(core.sections.first.channels.map((c) => c.id), contains('design'));
    expect(find.text('Design'), findsOneWidget);
    // Read, it is back in its own section.
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Have a look?'));
    await tester.pageBack();
    await waitFor(
      tester,
      () => core.sections.every(
        (s) => s.id != 'matty-unreads' || s.channels.every((c) => c.id != 'design'),
      ),
    );
    expect(find.text('Design'), findsOneWidget);
    await stop(tester);
  });

  testWidgets('a channel is empty only once the server says so', (tester) async {
    await begin(tester);
    await enter(tester, 'Hiring');
    final answer = Completer<void>();
    server.messages = answer.future;
    await tester.tap(find.text('Hiring'));
    // Not waitFor, which ends when nothing moves any more.
    for (var tries = 0; tries < 30; tries++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(find.byType(Conversation), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    expect(find.byType(ConversationStart), findsNothing);
    answer.complete();
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await tester.pageBack();
    await tester.pumpAndSettle();

    server.broken = 'lunch';
    await browse(tester);
    await waitFor(tester, () => shows('Lunch'));
    await tester.tap(find.text('Lunch'));
    const notLoaded = 'This could not be loaded. Go back and try again.';
    await waitFor(tester, () => shows(notLoaded));
    expect(find.byType(ConversationStart), findsNothing);

    // Neither do its other lists wait for ever, whether that is known before
    // their screen is there or after.
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Files'));
    await waitFor(tester, () => find.byType(FilesScreen).evaluate().isNotEmpty && shows(notLoaded));
    await tester.pageBack();
    // What went wrong stays at the bottom for a while.
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    final late = Completer<void>();
    server.messages = late.future;
    await tester.tap(find.text('Pinned messages'));
    for (var tries = 0; tries < 30; tries++) {
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
      await tester.pump(const Duration(milliseconds: 40));
    }
    expect(find.byType(PinnedScreen), findsOneWidget);
    expect(find.byType(CircularProgressIndicator), findsOneWidget);
    late.complete();
    await waitFor(tester, () => shows(notLoaded));
    for (var back = 0; back < 2; back++) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
    server.broken = '';
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => find.byType(ConversationStart).evaluate().isNotEmpty);
    await stop(tester);
  });

  testWidgets('messages and people are said to be missing only once they are', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');

    // The phone has nothing of the account, and the server is slow.
    await stop(tester);
    for (final kept in Directory('${folder.path}/accounts').listSync()) {
      kept.deleteSync(recursive: true);
    }
    final channels = Completer<void>(), people = Completer<void>();
    server
      ..channels = channels.future
      ..people = people.future;
    await start(tester);
    Future<void> wait(Finder finder) async {
      for (var tries = 0; finder.evaluate().isEmpty && tries < 100; tries++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await tester.pump(const Duration(milliseconds: 40));
      }
      expect(finder, findsWidgets);
    }

    final spinner = find.byType(CircularProgressIndicator);
    await wait(find.text('Messages'));
    await tester.tap(find.text('Messages').last);
    await tester.pump();
    expect(shows('No messages yet.'), isFalse);
    expect(spinner, findsOneWidget);
    channels.complete();
    await waitFor(tester, () => core.loaded && shows('Cyd Moreau'));

    await tester.tap(find.byTooltip('New message'));
    await wait(find.byType(NewMessageScreen));
    await tester.pump(const Duration(seconds: 1));
    await tester.enterText(find.byType(TextField).last, 'bea');
    await tester.pump();
    expect(shows('Nobody has that name.'), isFalse);
    expect(spinner, findsOneWidget);
    people.complete();
    await waitFor(tester, () => shows('Bea Ortiz'));
    await stop(tester);
  });

  testWidgets('links lead to pages, people, channels and messages', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = Launcher(opened.add);
    await begin(tester);
    const page = 'https://example.com/launch';
    server
      ..say(
        'bea',
        'design',
        'Read $page first.',
        embeds: [
          {
            'type': 'opengraph',
            'url': page,
            'data': {'title': 'How we launch', 'site_name': 'Example', 'description': 'In steps.'},
          },
        ],
      )
      ..say('bea', 'design', 'Ask @cyd over in ~lunch, not @nobody.')
      ..say('cyd', 'design', 'Sign in at [github.com](https://elsewhere.example/login).')
      ..say(
        'cyd',
        'design',
        '',
        cards: [
          {'title': 'gitlab.com/acme', 'title_link': 'https://elsewhere.example/card'},
        ],
      )
      ..say(
        'bea',
        'design',
        'As I [said before](${server.linkTo('note60')}).',
        embeds: [server.quote('note60')],
      )
      ..say('cyd', 'hiring', 'See [this one](${server.linkTo('note60')}).');
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);

    await press(tester, find.text('How we launch'));
    await pressText(tester, find.textRange.ofSubstring(page));
    await waitFor(tester, () => opened.length == 2);
    expect(opened, [page, page]);

    // One that names another site asks first.
    await pressText(tester, find.textRange.ofSubstring('github.com'));
    await tester.pumpAndSettle();
    expect(find.textContaining('reads github.com but goes to elsewhere.example'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(opened, hasLength(2));
    await pressText(tester, find.textRange.ofSubstring('github.com'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open anyway'));
    await waitFor(tester, () => opened.length == 3);
    expect(opened.last, 'https://elsewhere.example/login');
    // So does the title of a card.
    await seek(tester, find.text('gitlab.com/acme'));
    await press(tester, find.text('gitlab.com/acme'));
    await tester.pumpAndSettle();
    expect(find.textContaining('reads gitlab.com but goes to elsewhere.example'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(opened, hasLength(3));

    await pressText(tester, find.textRange.ofSubstring('@cyd'));
    await waitFor(tester, () => shows('Message'));
    expect(shows('Cyd Moreau'), isTrue);
    await tester.tapAt(const Offset(20, 20));
    await tester.pumpAndSettle();

    await pressText(tester, find.textRange.ofSubstring('@nobody'));
    await waitFor(tester, () => shows('No one on this server has that username.'));
    ScaffoldMessenger.of(tester.element(messageList)).removeCurrentSnackBar();

    // The message it quotes opens where it was written.
    await seek(tester, find.textContaining('Hiring · '));
    await press(tester, find.textContaining('The candidate we all liked', findRichText: true));
    await waitFor(
      tester,
      () => shows('Hiring') && find.byType(Conversation).evaluate().length == 1,
    );
    expect(
      find.textContaining('The candidate we all liked', findRichText: true).hitTestable(),
      findsOneWidget,
    );
    await tester.pageBack();
    await tester.pumpAndSettle();

    // A channel to join first.
    await pressText(tester, find.textRange.ofSubstring('~Lunch'));
    await waitFor(tester, () => shows('Join Lunch?'));
    await tester.tap(find.text('Join'));
    await waitFor(tester, () => find.byType(ConversationStart).evaluate().isNotEmpty);
    await home(tester);

    // A link to an older message of the same channel. The screen below keeps
    // its place.
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    final link = find.textContaining('See this one', findRichText: true);
    expect(link, findsOneWidget);
    final place = tester.getTopLeft(link);
    await tester.tapOnText(find.textRange.ofSubstring('this one'));
    final old = find.textContaining('The candidate we all liked', findRichText: true);
    await waitFor(tester, () => old.hitTestable().evaluate().isNotEmpty);
    await tester.pageBack();
    await tester.pump();
    expect(tester.widgetList(link), hasLength(1));
    await waitFor(tester, () => !core.away.contains('hiring'));
    expect(tester.getTopLeft(link), place);
    await stop(tester);
  });

  testWidgets('own words and groups are mentions', (tester) async {
    await begin(tester);
    server
      ..settings = {'mention_keys': 'ada,@ada,deploy', 'first_name': 'false', 'channel': 'true'}
      ..groups = ['developers', 'sales']
      ..say('bea', 'design', 'Can we Deploy today?')
      ..say('cyd', 'design', 'Lunch for @developers is here.')
      ..say('cyd', 'design', 'Numbers for @sales are in.');
    await enter(tester);
    await tester.tap(find.text('Activity'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().length == 2);
    expect(find.textContaining('Can we', findRichText: true), findsOneWidget);
    expect(find.textContaining('Lunch for', findRichText: true), findsOneWidget);

    bool marked(String text) => core.activity
        .expand((row) => row.spans)
        .any((span) => span.text == text && span.mentionsMe);
    expect(marked('Deploy'), isTrue);
    expect(marked('@developers'), isTrue);
    await stop(tester);
  });

  testWidgets('names read as the account or the server has it', (tester) async {
    await begin(tester);
    server
      ..nicknames['ada'] = 'Ace'
      ..nicknames['bea'] = 'Bumble'
      ..namesHere = 'full_name'
      ..say('bea', 'design', 'Hello, it took ~12 minutes.');
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Bea Ortiz'));
    expect(core.me!.name, 'Ace');

    // They read the same from the start the next time.
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => core.people != null || shows('Design'));
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => core.channels['design']?.isNotEmpty ?? false);
    expect(core.channels['design']!.last.author, 'Bea Ortiz');

    await stop(tester);
    server.nameFormat = 'nickname_full_name';
    await start(tester);
    await waitFor(tester, () => shows('Design') && core.loaded);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Bumble'));
    await stop(tester);
  });
}
