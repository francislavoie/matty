// What integrations send and ask.

import 'package:flutter/gestures.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/files.dart';
import 'package:matty/integrations.dart';
import 'package:matty/message.dart';
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import 'support.dart';

void main() {
  setUpAll(loadRust);

  testWidgets('an integration has buttons, menus and forms', (tester) async {
    await begin(tester);
    server.offerDeploy();
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);

    // What it answers is for the user alone, until they dismiss it.
    await tester.tap(find.text('Approve'));
    await tester.pump();
    expect(core.acting, hasLength(1));
    await waitFor(tester, () => shows('Only visible to you') && core.acting.isEmpty);
    expect(server.pressed, ['approve']);
    await tester.longPress(find.textContaining('You approved 1842.', findRichText: true));
    await tester.pumpAndSettle();
    expect(find.text('Copy text'), findsOneWidget);
    expect(find.text('Reply in thread'), findsNothing);
    expect(find.text('Delete message'), findsNothing);
    await tester.tap(find.text('Dismiss').last);
    await waitFor(tester, () => !shows('Only visible to you'));

    // A refusal says so, and the button can be pressed again.
    await tester.tap(find.text('Reject'));
    await waitFor(tester, () => find.textContaining('asleep').evaluate().isNotEmpty);
    expect(core.acting, isEmpty);
    ScaffoldMessenger.of(tester.element(find.text('Where'))).removeCurrentSnackBar();
    await tester.pumpAndSettle();

    // A short menu is a sheet, and people have a screen with a search box.
    await tester.tap(find.text('Where'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Production'));
    await waitFor(tester, () => server.pressed.last == 'where production' && core.acting.isEmpty);
    expect(shows('Production'), isTrue);
    await tester.tap(find.text('Assign to'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'cyd');
    await tester.pumpAndSettle();
    await tester.tap(find.byType(ListTile).first);
    await waitFor(tester, () => server.pressed.last == 'assign cyd' && core.acting.isEmpty);

    // A form for another device of the user stays away.
    server.openForm('elsewhere');
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 300)));
    await tester.pumpAndSettle();
    expect(find.byType(FormScreen), findsNothing);

    await tester.tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    expect(find.text('Plan the release'), findsOneWidget);
    expect(find.text('Mon, Jan 11, 2027'), findsOneWidget);
    Future<void> tap(Finder what) async {
      // A box that was just typed in scrolls into view first.
      await tester.pumpAndSettle();
      await tester.ensureVisible(what);
      await tester.pumpAndSettle();
      await tester.tap(what);
    }

    // What the phone can tell is not sent.
    await tester.enterText(find.byType(TextField).at(0), 'no');
    await tester.enterText(find.byType(TextField).at(1), '7');
    await tap(find.text('Next'));
    await tester.pumpAndSettle();
    expect(find.text('Must be at least 3 characters.'), findsOneWidget);
    expect(find.text('This field is required.'), findsOneWidget);
    expect(server.sent, isEmpty);

    // The integration finds what the user looks for.
    await tap(find.text('Pick a cluster'));
    await waitFor(tester, () => shows('Oslo') && shows('Mumbai'));
    await tester.enterText(find.byType(TextField).last, 'mum');
    await waitFor(tester, () => shows('Mumbai') && !shows('Oslo'));
    await tester.tap(find.text('Mumbai'));
    await tester.pumpAndSettle();
    await tap(find.text('Choose'));
    await tester.pumpAndSettle();
    final people = find.descendant(of: find.byType(ChoiceScreen), matching: find.byType(ListTile));
    await tester.tap(people.at(0));
    await tester.tap(people.at(1));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();

    // It refuses a name, and then has another step.
    await tester.enterText(find.byType(TextField).at(0), 'taken');
    await tap(find.text('Next'));
    await waitFor(tester, () => shows('Another release has this name.'));
    expect(find.text('That did not work.'), findsOneWidget);
    await tester.enterText(find.byType(TextField).at(0), 'Winter');
    await tap(find.text('Next'));
    await waitFor(tester, () => shows('Plan the rollout'));
    final first = server.sent.last['submission']! as Map<String, Object?>;
    expect(first, {
      'name': 'Winter',
      'tickets': 7,
      'notes': null,
      'cluster': 'mumbai',
      'reviewers': hasLength(2),
      'day': '2027-01-11',
      'start': '2027-01-11T09:30:00Z',
    });
    expect(server.sent.last['channel_id'], 'design');
    expect(server.sent.last['team_id'], 'team');

    // A choice changes the form.
    await tester.tap(find.text('Everyone at once'));
    await waitFor(tester, () => shows('I am sure'));
    final changed = server.sent.last['submission']! as Map<String, Object?>;
    expect(changed['selected_field'], 'rollout');
    await tester.tap(find.text('Plan it'));
    await tester.pumpAndSettle();
    expect(find.text('This field is required.'), findsOneWidget);
    await tester.tap(find.text('I am sure'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Plan it'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isEmpty);
    final last = server.sent.last['submission']! as Map<String, Object?>;
    expect((last['name'], last['rollout'], last['sure']), ('Winter', 'all', true));

    // Closing it is told to the integration that asked for that.
    await tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    await tester.tap(find.byType(CloseButton));
    await waitFor(tester, () => server.sent.last['cancelled'] == true);
    expect(find.byType(FormScreen), findsNothing);
    await stop(tester);
  });

  testWidgets('an integration\'s card and form fit large text', (tester) async {
    await begin(tester);
    server.offerDeploy();
    await enter(tester);
    onSmallPhone(tester);
    await tester.pumpAndSettle();
    await reveal(tester, 'Design');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Message).evaluate().isNotEmpty);
    await toNewest(tester);
    await tester.ensureVisible(find.text('Plan'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Plan'));
    await waitFor(tester, () => find.byType(FormScreen).evaluate().isNotEmpty);
    for (final label in ['Notes (optional)', 'Day', 'Start (optional)', 'Next']) {
      await reveal(tester, label);
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      expect(tester.takeException(), isNull);
    }
    await stop(tester);
  });

  testWidgets('pictures written into a message', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = Launcher(opened.add);
    await begin(tester);
    const page = 'https://example.com/builds';
    final [plan, badge] = [
      for (final name in ['plan', 'badge']) '${server.address}/$name.png',
    ];
    server.say(
      'bea',
      'design',
      'The room: ![Floor plan]($plan) It is bright. [![Build]($badge =60x40)]($page)',
      images: {
        plan: {'width': 400, 'height': 200},
        badge: {'width': 120, 'height': 80},
      },
    );
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(AttachedImage).evaluate().length == 2);
    await toNewest(tester);
    expect(find.textContaining('It is bright.', findRichText: true), findsOneWidget);
    expect(find.textContaining('![', findRichText: true), findsNothing);

    // One is a link, and the other opens large.
    await tester.tap(find.byType(AttachedImage).last);
    await waitFor(tester, () => opened.isNotEmpty);
    expect(opened, [page]);
    expect(find.byType(ImageScreen), findsNothing);
    // One that names another site asks first, like a link in words.
    server.say(
      'bea',
      'design',
      '[![github.com/acme]($badge =60x40)](https://elsewhere.example/login)',
      images: {
        badge: {'width': 120, 'height': 80},
      },
    );
    final disguised = find.byWidgetPredicate(
      (widget) => widget is AttachedImage && widget.image.name == 'github.com/acme',
    );
    await waitFor(tester, () => disguised.evaluate().isNotEmpty);
    await press(tester, disguised);
    await tester.pumpAndSettle();
    expect(find.textContaining('reads github.com but goes to elsewhere.example'), findsOneWidget);
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(opened, [page]);
    // It is not on the server, so its name takes its place.
    await waitFor(tester, () => shows('Floor plan'));
    await press(tester, find.text('Floor plan'));
    await tester.pumpAndSettle();
    expect(find.byType(ImageScreen), findsOneWidget);
    await tester.tap(find.text('Could not load it. Try again'));
    // Not before it is clear that this is not the first of two taps.
    await tester.pump(kDoubleTapTimeout);
    await tester.pump();
    expect(shows('Could not load it. Try again'), isFalse);
    await waitFor(tester, () => shows('Could not load it. Try again'));
    await stop(tester);
  });

  testWidgets('a message is reported to the reviewers', (tester) async {
    await begin(tester);
    server.takeReports();
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => core.channels['town']?.last.canFlag ?? false);
    await tester.pumpAndSettle();
    final post = core.channels['town']!.last;
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Quarantine for Review'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Quarantine for Review'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.ensureVisible(find.text('Submit'));
    await tester.tap(find.text('Submit'));
    await tester.pumpAndSettle();
    expect(shows('Please select a reason for quarantining this message.'), isTrue);
    expect(find.textContaining('Please add a comment'), findsOneWidget);
    expect(server.reports, isEmpty);

    await tester.ensureVisible(find.text('Select a reason'));
    await tester.tap(find.text('Select a reason'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Other'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), ' Not for everyone. ');
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Submit'));
    await tester.tap(find.text('Submit'));
    await waitFor(tester, () => server.reports.isNotEmpty);
    expect(server.reports.single.$1, post.id);
    expect(server.reports.single.$2, {'reason': 'Other', 'comment': 'Not for everyone.'});
    await tester.pumpAndSettle();
    expect(shows('Message sent to Content Reviewers.'), isTrue);
    await stop(tester);
  });

  testWidgets('previews are closed or gone, as the user wants them', (tester) async {
    await begin(tester);
    server
      ..preferences[('display_settings', 'collapse_previews')] = 'true'
      ..say(
        'bea',
        'design',
        'https://example.com/plan',
        embeds: [
          {
            'type': 'opengraph',
            'url': 'https://example.com/plan',
            'data': {'title': 'The plan', 'url': 'https://example.com/plan'},
          },
        ],
      );
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Show preview'));
    await toNewest(tester);
    expect(find.text('The plan'), findsNothing);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Show preview'));
    await tester.pumpAndSettle();
    expect(find.text('The plan'), findsOneWidget);
    await tester.tap(find.text('Hide preview'));
    await tester.pumpAndSettle();
    expect(find.text('The plan'), findsNothing);
    server.prefer('display_settings', 'collapse_previews', 'false');
    await waitFor(tester, () => shows('The plan') && !shows('Show preview'));
    server.prefer('display_settings', 'link_previews', 'false');
    await waitFor(tester, () => !shows('The plan'));
    await stop(tester);
  });
}
