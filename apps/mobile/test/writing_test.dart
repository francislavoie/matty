// Writing, sending and changing messages.

import 'dart:async';
import 'dart:collection';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/commands.dart';
import 'package:matty/conversation.dart';
import 'package:matty/files.dart';
import 'package:matty/integrations.dart';
import 'package:matty/message.dart';
import 'package:matty/sign_in.dart';
import 'package:matty/src/rust/api/actions.dart' as rust;

import 'support.dart';

void main() {
  setUpAll(loadRust);

  testWidgets('a message is tried again, edited and deleted', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    await tester.enterText(find.byType(TextField), 'Refused');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => shows('Try again'));
    expect(find.textContaining('Not sent. '), findsOneWidget);
    await tester.tap(find.text('Try again'));
    await waitFor(tester, () => !shows('Try again') && core.channels['town']!.last.canEdit);

    Future<void> choose(Finder message, String action) async {
      await tester.longPress(message);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text(action));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
      await tester.pumpAndSettle();
    }

    // Someone else's message is not the user's to change.
    await tester.longPress(find.byType(Message).last);
    await tester.pumpAndSettle();
    expect(find.text('Copy text'), findsOneWidget);
    expect(find.text('Edit message'), findsNothing);
    expect(find.text('Delete message'), findsNothing);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();

    // The list is drawn from the newest up.
    Finder newest() => find.byType(Message).first;
    await choose(newest(), 'Edit message');
    await tester.enterText(find.byType(TextField), 'Never mind');
    await tester.tap(find.byTooltip('Cancel'));
    await tester.pumpAndSettle();
    expect(find.widgetWithText(TextField, 'Never mind'), findsNothing);
    await choose(newest(), 'Edit message');
    expect(find.widgetWithText(TextField, 'Refused'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'Accepted');
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => shows('Edited') && find.byTooltip('Save').evaluate().isEmpty);
    expect(find.textContaining('Accepted', findRichText: true), findsOneWidget);

    // What it said before is brought back, and that is undone.
    await tester.tap(find.text('Edited'));
    await waitFor(tester, () => shows('Edit history') && shows('Restore'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Current version'), findsOneWidget);
    expect(find.textContaining('Refused', findRichText: true), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Restore'));
    await waitFor(
      tester,
      () => server.message(core.channels['town']!.last.id) == 'Refused' && shows('Undo'),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Undo'));
    await waitFor(
      tester,
      () => find.textContaining('Accepted', findRichText: true).evaluate().isNotEmpty,
    );
    await tester.pumpAndSettle();
    await tester.longPress(newest());
    await tester.pumpAndSettle();
    await tester.tap(find.text('View edit history'));
    await waitFor(tester, () => find.text('Restore').evaluate().length == 3);
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    await choose(newest(), 'Delete message');
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => !shows('Edited'));
    expect(find.textContaining('Accepted', findRichText: true), findsNothing);
    await stop(tester);
  }, variant: const TargetPlatformVariant({.iOS, .android}));

  testWidgets('a message is forwarded', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');

    Future<void> forward(String text) async {
      // What the last one said lies over the newest message.
      await tester.pump(const Duration(seconds: 5));
      await tester.pumpAndSettle();
      await tester.longPress(
        find.ancestor(
          of: find.textContaining(text, findRichText: true),
          matching: find.byType(Message),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.text('Forward'));
      await tester.pumpAndSettle();
    }

    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('See you there.'));
    await forward('Lunch is at one');
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Design').last);
    await tester.pumpAndSettle();
    expect(find.text('Forward to Design'), findsOneWidget);
    await tester.enterText(find.byType(TextField), ' Free food ');
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last).startsWith('Free food'));
    expect(server.message(server.last), 'Free food\n${server.linkTo('post1')}');
    expect(find.text('Forwarded to Design'), findsOneWidget);
    expect(find.byType(Conversation), findsOneWidget);
    expect(find.text('Forward to'), findsNothing);

    // Bea has no direct message with Ada yet, so the server makes it.
    await forward('See you there.');
    await tester.enterText(find.byType(TextField), 'bea');
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.tap(find.text('Bea Ortiz').last);
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last) == server.linkTo('post2'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.pageBack();
    await tester.pumpAndSettle();

    // A private channel's messages stay in it.
    await tester.tap(find.text('Hiring'));
    await waitFor(tester, () => shows('Note 200'));
    await forward('Note 200');
    expect(
      find.text('This message is from a private channel, so it can only be shared in Hiring.'),
      findsOneWidget,
    );
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last) == server.linkTo('note200'));
    await stop(tester);
  });

  testWidgets('a file is attached, sent and fetched again', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    // The pickers are the phone's own, so this starts from what they answer.
    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    core
      ..attach('town', '', path: notes.path, name: 'notes.txt')
      ..attach('town', '', path: '${folder.path}/gone.txt', name: 'gone.txt');
    // The other one has to be up too, or its spinner never settles.
    await waitFor(
      tester,
      () =>
          find.textContaining('could not read').evaluate().isNotEmpty &&
          find.byType(CircularProgressIndicator).evaluate().isEmpty,
    );
    VoidCallback? send() => tester
        .widget<IconButton>(
          find.ancestor(of: find.byTooltip('Send'), matching: find.byType(IconButton)),
        )
        .onPressed;
    // Not without a file the user meant to send.
    expect(send(), isNull);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.drag(find.text('notes.txt'), const Offset(-300, 0));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Remove gone.txt'));
    await waitFor(tester, () => send() != null);
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => find.byType(AttachedFile).evaluate().isNotEmpty);
    expect(find.byType(AttachedFiles), findsNothing);
    expect(find.text('16 bytes'), findsOneWidget);

    final file = core.channels['town']!.last.files.single;
    // Tapped twice, it still opens once.
    final paths = <String?>[];
    for (var taps = 0; taps < 2; taps++) {
      unawaited(core.download(file.id, file.name).then(paths.add));
    }
    await waitFor(tester, () => paths.length == 2);
    expect(File(paths.nonNulls.single).readAsStringSync(), 'Bring the plans.');
    await stop(tester);
  });

  testWidgets('files stay with a draft', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    Future<void> open() async {
      await tester.tap(find.text('Town Square'));
      await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
      await tester.pump(const Duration(seconds: 1));
    }

    await open();
    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    await tester.enterText(find.byType(TextField), 'Here they are');
    core.attach('town', '', path: notes.path, name: 'notes.txt');
    // Left before it was up.
    await tester.pageBack();
    await waitFor(tester, () => core.draft('town', '')?.files.length == 1);

    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Drafts') && core.loaded);
    await tester.tap(find.text('Drafts'));
    await waitFor(tester, () => shows('notes.txt'));
    expect(shows('Here they are'), isTrue);
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();
    await open();
    expect(shows('notes.txt'), isTrue);

    // The phone may close the app while it is out of sight.
    await tester.enterText(find.byType(TextField), 'Here they all are');
    for (final state in const <AppLifecycleState>[.inactive, .hidden, .inactive, .resumed]) {
      tester.binding.handleAppLifecycleStateChanged(state);
    }
    await waitFor(tester, () => core.draft('town', '')?.text == 'Here they all are');
    await tester.tap(find.byTooltip('Send'));
    await waitFor(tester, () => find.byType(AttachedFile).evaluate().isNotEmpty);
    await waitFor(tester, () => core.draft('town', '') == null);
    expect(find.byType(AttachedFiles), findsNothing);

    // The session ends in the middle of a message.
    await tester.enterText(find.byType(TextField), 'Not lost');
    server.ended = true;
    unawaited(rust.browseChannels());
    await waitFor(tester, () => shows('Your session ended'));
    server.ended = false;
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isNotEmpty);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded);
    await waitFor(tester, () => core.draft('town', '')?.text == 'Not lost');
    await stop(tester);
  });

  testWidgets('a reply in the channel is edited, forwarded and answered with a command', (
    tester,
  ) async {
    await begin(tester);
    server
      ..preferences[('display_settings', 'collapsed_reply_threads')] = 'off'
      ..preferences[('display_settings', 'use_military_time')] = 'true'
      ..preferences[('display_settings', 'name_format')] = 'username'
      ..say('ada', 'town', 'On my way.', root: 'post0');
    final reply = server.last;
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('Replied to bea: Welcome to the new workspace.'));

    Future<void> choose(String text, String action) async {
      await tester.pumpAndSettle();
      await tester.longPress(
        find.ancestor(
          of: find.textContaining(text, findRichText: true),
          matching: find.byType(Message),
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text(action));
      await tester.pumpAndSettle();
      await tester.tap(find.text(action));
    }

    await choose('On my way.', 'Edit message');
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Nearly there.');
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => shows('Edited') && find.byTooltip('Save').evaluate().isEmpty);
    await tester.tap(find.text('Edited'));
    await waitFor(tester, () => shows('Restore'));
    await tester.pumpAndSettle();
    expect(find.textContaining(RegExp(r'^Earlier version\n.* at \d\d:\d\d$')), findsOneWidget);
    await tester.pageBack();

    // Names in the list of places read as the user has them.
    await choose('Nearly there.', 'Forward');
    await tester.pumpAndSettle();
    expect(find.text('cyd'), findsWidgets);
    expect(find.text('Cyd Moreau'), findsNothing);
    await tester.tap(find.text('Design').last);
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, 'Forward'));
    await waitFor(tester, () => server.message(server.last) == server.linkTo(reply));
    await tester.pump(const Duration(seconds: 5));

    await choose('Nearly there.', 'Reply in thread');
    await waitFor(tester, () => shows('Thread'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, '/deploy staging');
    await tester.pump();
    await tester.tap(find.byTooltip('Send').last);
    await waitFor(tester, () => shows('Only visible to you'));
    expect(server.commands.single['root_id'], 'post0');
    await stop(tester);
  });

  testWidgets('a message can be as long as the server takes, and be come back to', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Composer).evaluate().isNotEmpty);
    bool canSend() =>
        tester
            .widget<IconButton>(
              find.ancestor(of: find.byTooltip('Send'), matching: find.byType(IconButton)),
            )
            .onPressed !=
        null;
    for (final (length, says, can) in [
      (3599, null, true),
      (3600, '3600 of 4000 characters', true),
      (4000, '4000 of 4000 characters', true),
      (4002, '2 characters too long', false),
    ]) {
      await tester.enterText(find.byType(TextField), '🎉' * length);
      await tester.pump();
      expect(find.textContaining('characters'), says == null ? findsNothing : findsOneWidget);
      if (says != null) expect(find.text(says), findsOneWidget);
      expect(canSend(), can);
    }
    await tester.enterText(find.byType(TextField), '');

    Future<void> remind(String when) async {
      await tester.longPress(find.byType(Message).first);
      await tester.pumpAndSettle();
      await reveal(tester, 'Remind me');
      await tester.tap(find.text('Remind me'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(when));
      await tester.pumpAndSettle();
    }

    int minutesUntil() =>
        (server.reminder!.$2 - DateTime.now().millisecondsSinceEpoch ~/ 1000) ~/ 60;
    await remind('In 1 hour');
    await waitFor(tester, () => server.reminder != null);
    expect(minutesUntil(), inInclusiveRange(58, 60));
    server.reminder = null;
    await remind('Another time');
    if (defaultTargetPlatform == TargetPlatform.iOS) {
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await tester.tap(find.text('Done'));
    } else {
      // Android asks for the day, then the time.
      await tester.tap(find.text('OK'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('OK'));
    }
    await waitFor(tester, () => server.reminder != null);
    expect(minutesUntil(), inInclusiveRange(0, 60));
    await stop(tester);
  }, variant: const TargetPlatformVariant({.iOS, .android}));

  testWidgets('slash commands are listed, run and refused', (tester) async {
    await begin(tester);
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    final box = find.descendant(of: find.byType(Composer), matching: find.byType(TextField));
    String written() => tester.widget<TextField>(box).controller!.text;
    Finder row(String line) => find.descendant(
      of: find.byType(CommandList),
      matching: find.textContaining(line, findRichText: true),
    );
    bool lists(String line) => row(line).evaluate().isNotEmpty;
    Future<void> send(String line) async {
      await tester.enterText(box, line);
      await tester.pump();
      await tester.tap(find.byTooltip('Send'));
    }

    // Mattermost's own are there at once, and nothing moves as others join.
    await tester.tap(box);
    await tester.pumpAndSettle();
    await tester.enterText(box, '/');
    await tester.pump();
    final first = tester.getRect(row('/away'));
    await waitFor(
      tester,
      () => tester.widget<CommandList>(find.byType(CommandList)).rows.length > 23,
    );
    expect(tester.getRect(row('/away')), first);
    await tester.enterText(box, '/sh');
    await waitFor(tester, () => lists('Shrug in the server’s words'));
    expect(lists('/shortcuts'), isFalse);
    await tester.enterText(box, 'no/sh');
    await tester.pump();
    expect(find.byType(CommandList).hitTestable(), findsNothing);

    // Past the name, what the server says may follow.
    await tester.enterText(box, '/dep');
    await waitFor(tester, () => lists('/deploy'));
    await tester.tap(row('/deploy'));
    await waitFor(tester, () => lists('/deploy staging'));
    expect(written(), '/deploy ');
    await tester.tap(row('/deploy staging'));
    await tester.pumpAndSettle();
    expect(written(), '/deploy staging ');

    // It stays until the server has taken it, and is no message.
    final taken = Completer<void>();
    server.running = taken.future;
    await tester.enterText(box, '/deploy staging 1842');
    await tester.pump();
    await tester.tap(find.byTooltip('Send'));
    await tester.pump();
    expect(written(), '/deploy staging 1842');
    expect(find.bySemanticsLabel('Sending'), findsOneWidget);
    taken.complete();
    await waitFor(tester, () => written().isEmpty);
    await waitFor(tester, () => shows('Only visible to you'));
    expect(find.textContaining('Deploying staging 1842.', findRichText: true), findsOneWidget);
    expect(server.commands.single, {
      'command': '/deploy staging 1842',
      'channel_id': 'design',
      'team_id': 'team',
    });
    await send('/app');
    await waitFor(
      tester,
      () => find.textContaining('The app says hello.', findRichText: true).evaluate().isNotEmpty,
    );

    // A refusal keeps the line, and goes when that changes.
    const refusal = "Command with a trigger of 'nope' not found.";
    await send('/nope');
    await waitFor(tester, () => shows(refusal));
    expect(written(), '/nope');
    await tester.enterText(box, '/nop');
    await tester.pump();
    expect(shows(refusal), isFalse);

    // The form it opens is for this channel.
    await send('/plan');
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    await tester.tap(find.byType(CloseButton));
    await waitFor(tester, () => server.sent.isNotEmpty);
    expect((server.sent.last['channel_id'], server.sent.last['team_id']), ('design', 'team'));

    // What the app does itself.
    await send('/code let x = 1;');
    await waitFor(
      tester,
      () => find.textContaining('let x', findRichText: true).evaluate().isNotEmpty,
    );
    await send('/mute');
    await waitFor(tester, () => server.notify('design')['mark_unread'] == 'mention');
    expect(shows('Channel muted.'), isTrue);
    ScaffoldMessenger.of(tester.element(box)).removeCurrentSnackBar();
    await tester.pumpAndSettle();
    await send('/collapse');
    await waitFor(
      tester,
      () => server.preferences[('display_settings', 'collapse_previews')] == 'true',
    );
    ScaffoldMessenger.of(tester.element(box)).removeCurrentSnackBar();
    await tester.pumpAndSettle();
    await send('/header');
    await tester.pumpAndSettle();
    expect(find.text('Edit channel'), findsOneWidget);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    expect(written(), isEmpty);
    await send('/search icons');
    await waitFor(tester, () => find.text('Search').evaluate().isNotEmpty && core.found != null);
    await tester.tap(find.byType(BackButton));
    await tester.pumpAndSettle();
    await send('/leave');
    await tester.pumpAndSettle();
    expect(find.text('Leave Design?'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    final ran = server.commands.length;

    // A place to go opens like a link.
    await send('/join town');
    await waitFor(tester, () => find.text('Message Town Square').evaluate().isNotEmpty);
    expect(server.commands, hasLength(ran + 1));
    await send('/settings');
    await tester.pumpAndSettle();
    expect(find.text('Edit profile'), findsOneWidget);
    expect(find.byType(Conversation), findsNothing);
    await stop(tester);
  });

  testWidgets('a slash command of a thread runs there, and large text fits', (tester) async {
    await begin(tester);
    server.say('cyd', 'town', 'In here.', root: 'post0');
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => shows('1 reply'));
    await tester.tap(find.text('1 reply'));
    await waitFor(tester, () => shows('Thread'));
    final box = find.byType(TextField).last;
    await tester.enterText(box, '/deploy staging');
    await tester.pump();
    await tester.tap(find.byTooltip('Send').last);
    await waitFor(tester, () => shows('Only visible to you'));
    expect(server.commands.single['root_id'], 'post0');
    await tester.tap(find.text('Dismiss').last);
    await tester.pumpAndSettle();

    onSmallPhone(tester);
    await tester.pumpAndSettle();
    await tester.tap(box);
    await tester.enterText(box, '/d');
    await waitFor(
      tester,
      () => find.textContaining('/deploy', findRichText: true).evaluate().isNotEmpty,
    );
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    expect(tester.takeException(), isNull);
    await tester.enterText(box, '/a-command-that-nobody-made');
    await tester.pump();
    await tester.tap(find.byTooltip('Send').last);
    await waitFor(tester, () => find.textContaining('not found.').evaluate().isNotEmpty);
    expect(tester.takeException(), isNull);
    await stop(tester);
  });
}
