// Searching, and going back.

import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/conversation.dart';
import 'package:matty/activity.dart';
import 'package:matty/lists.dart';
import 'package:matty/src/rust/api/actions.dart' as rust;

import 'support.dart';

void main() {
  setUpAll(loadRust);

  testWidgets('a message is searched for, shown in its channel and saved', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await openSearch(tester);
    await tester.enterText(find.byType(TextField), 'candidate');
    await tester.pump();
    await tester.tap(find.text('Search messages for “candidate”'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    await waitFor(tester, () => shows('Cyd Moreau in Hiring') || shows('Bea Ortiz in Hiring'));
    await tester.tap(find.byType(ActivityTile));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    // In its place, with what was said before and after it.
    final message = find.textContaining('The candidate we all liked', findRichText: true);
    expect(message.hitTestable(), findsOneWidget);
    expect(find.textContaining('Note 59', findRichText: true), findsOneWidget);
    expect(find.textContaining('Note 61', findRichText: true), findsOneWidget);
    expect(core.away, contains('hiring'));

    // What is around it stays when it is deleted.
    final next = find.textContaining('Note 61', findRichText: true);
    final below = tester.getCenter(next).dy;
    await tester.runAsync(() => rust.deleteMessage(postId: 'note60'));
    await waitFor(tester, () => message.evaluate().isEmpty);
    expect(tester.getCenter(next).dy, moreOrLessEquals(below, epsilon: .01));
    expect(find.byTooltip('Newest messages'), findsOneWidget);

    // Pages on both sides come without moving it.
    final had = core.channels['hiring']!.length;
    await tester.fling(messageList, const Offset(0, -6000), 6000);
    await waitFor(tester, () => core.channels['hiring']!.length > had);
    expect(message, findsNothing);
    await tester.tap(find.byTooltip('Newest messages'));
    await waitFor(tester, () => core.away.isEmpty);
    expect(find.byTooltip('Newest messages'), findsNothing);
    final newest = find.textContaining('Note 200', findRichText: true);
    expect(newest, findsOneWidget);

    await tester.longPress(newest);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save message'));
    await tester.pumpAndSettle();
    await tester.longPress(newest);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Pin to channel'));
    await waitFor(tester, () => core.channels['hiring']!.last.pinned);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    expect(find.descendant(of: find.byType(ListTile), matching: find.text('1')), findsOneWidget);
    await tester.tap(find.text('Pinned messages'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    expect(newest, findsOneWidget);
    await home(tester);
    await tester.tap(find.text('Saved'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    expect(newest, findsOneWidget);
    await stop(tester);
  });

  testWidgets('files are listed for a channel, found by name and lead to their message', (
    tester,
  ) async {
    await begin(tester);
    server.say(
      'cyd',
      'design',
      'What it will cost.',
      root: 'post3',
      file: ('Launch budget.txt', utf8.encode('Not much.')),
    );
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Files'));
    await waitFor(tester, () => shows('Launch budget.txt') && shows('Launch plan.csv'));
    expect(find.textContaining('Cyd Moreau · '), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'plan');
    await tester.pump();
    expect(shows('Launch budget.txt'), isFalse);
    expect(shows('Launch plan.csv'), isTrue);

    // Or by what they are and who sent them.
    await tester.tap(find.byTooltip('Clear'));
    await tester.pump();
    await tester.tap(find.text('All file types'));
    await tester.pumpAndSettle();
    expect(shows('Audio'), isFalse);
    await tester.tap(find.text('Documents'));
    await tester.pumpAndSettle();
    expect(shows('Launch budget.txt'), isTrue);
    expect(shows('Launch plan.csv'), isFalse);
    await tester.tap(find.text('From anyone'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    expect(shows('No files match.'), isTrue);
    await tester.tap(find.text('Documents'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('All file types'));
    await tester.pumpAndSettle();
    expect(shows('Launch plan.csv'), isTrue);
    expect(shows('Launch budget.txt'), isFalse);
    await home(tester);

    await openSearch(tester);
    await search(tester, 'launch');
    await tester.tap(find.text('Files'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Bea Ortiz in Design · '), findsOneWidget);

    // One in a reply leads to its thread, as the channel does not show it.
    await tester.tap(find.byTooltip('More for Launch budget.txt'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Go to message'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(shows('Thread'), isTrue);
    expect(find.textContaining('What it will cost.', findRichText: true), findsOneWidget);
    await stop(tester);
  });

  testWidgets('a search is offered again, until it is cleared', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    // Without words, it says what a search can do.
    await openSearch(tester);
    expect(shows('Recent searches'), isFalse);
    await tester.tap(find.text('from:ada'));
    await tester.pump();
    expect(find.widgetWithText(TextField, 'from:'), findsOneWidget);
    await search(tester, 'lunch');
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);

    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await openSearch(tester);
    expect(shows('Recent searches'), isTrue);
    await tester.tap(find.text('lunch'));
    await waitFor(tester, () => find.byType(ActivityTile).evaluate().isNotEmpty);
    await tester.tap(find.byTooltip('Clear'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Clear'));
    await tester.pumpAndSettle();
    expect(shows('lunch'), isFalse);
    await stop(tester);
  });

  testWidgets('Android’s back closes a search, goes Home, and only then leaves', (tester) async {
    await begin(tester);
    await enter(tester);
    var left = 0;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (
      call,
    ) async {
      if (call.method == 'SystemNavigator.pop') left++;
      return null;
    });
    Future<void> back() async {
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
    }

    await openSearch(tester);
    await back();
    expect(find.byType(SearchScreen), findsNothing);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    expect(shows('Design'), isFalse);
    await back();
    expect(shows('Design'), isTrue);
    expect(left, 0);
    await back();
    expect(left, 1);
    await stop(tester);
  });
}
