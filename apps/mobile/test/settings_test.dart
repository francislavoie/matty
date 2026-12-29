// The user’s own settings.

import 'dart:collection';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/foundation.dart';
import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/about.dart';
import 'package:matty/parts.dart';
import 'package:matty/sign_in.dart';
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

  testWidgets('a picture is changed and removed, and other people’s follow', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => core.channels['town']?.isNotEmpty ?? false);
    expect(core.avatars, isEmpty);
    await tester.runAsync(() async => server.picture('bea', red));
    await waitFor(tester, () => core.avatars.containsKey('bea'));
    expect(core.avatars['bea'], red);
    await tester.pageBack();
    await tester.pumpAndSettle();

    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Change picture'));
    await tester.pumpAndSettle();
    expect(find.text('Remove picture'), findsNothing);
    final picker = ImagePickerPlatform.instance = Photos(folder.path);
    await tester.tap(find.text('Choose a photo'));
    await waitFor(tester, () => core.avatars.containsKey('ada'));
    expect(core.avatars['ada'], red);
    expect(picker.asked!.maxWidth, 1024);
    await waitFor(tester, () => find.byType(CircularProgressIndicator).evaluate().isEmpty);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));

    await tester.tap(find.text('Change picture'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove picture'));
    await waitFor(tester, () => listEquals(core.avatars['ada'], FakeServer.generated));
    await waitFor(tester, () => !core.me!.hasPicture);
    await stop(tester);
  });

  testWidgets('a status and a profile stay open until the server takes them', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();

    server.refusesProfile = true;
    await tester.tap(find.text('Set a status'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('In a meeting'));
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.byType(SnackBar).evaluate().isNotEmpty);
    expect(find.widgetWithText(TextField, 'In a meeting'), findsOneWidget);
    server.refusesProfile = false;
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.status != null);
    await tester.pumpAndSettle();
    expect(find.text('Clear after'), findsNothing);
    expect(server.status!['duration'], 'one_hour');
    final ends = core.me!.status!.until;

    // Changing its words does not change when it ends.
    await tester.tap(find.text('In a meeting'));
    await tester.pumpAndSettle();
    expect(find.textContaining('Until '), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'In a long meeting');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.status!.text == 'In a long meeting');
    await tester.pumpAndSettle();
    expect(core.me!.status!.until, ends);
    expect(server.status!['duration'], 'date_and_time');
    // One that stays keeps staying.
    await tester.tap(find.text('In a long meeting'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Clear after'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Don’t clear'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.status!.until == 0);
    await tester.pumpAndSettle();
    await tester.tap(find.text('In a long meeting'));
    await tester.pumpAndSettle();
    expect(find.text('Don’t clear'), findsOneWidget);
    // Nothing changed, so there is nothing to wait for.
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.text('Clear after'), findsNothing);

    server.refusesProfile = true;
    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).at(2), 'Countess');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.byType(SnackBar).evaluate().isNotEmpty);
    expect(find.widgetWithText(TextField, 'Countess'), findsOneWidget);
    server.refusesProfile = false;
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.profile.nickname == 'Countess');
    await tester.pumpAndSettle();
    expect(find.text('Job title'), findsNothing);
    await stop(tester);
  });

  testWidgets('the password is changed and other devices are signed out', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Mac OS · Chrome'));
    expect(find.text('iOS'), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));

    await tester.tap(find.text('Sign out').last);
    await tester.pumpAndSettle();
    expect(find.textContaining('Mac OS · Chrome has to sign in again.'), findsOneWidget);
    await tester.tap(find.text('Sign out').last);
    await waitFor(tester, () => !shows('Mac OS · Chrome'));
    expect(server.devices.keys, ['phone']);

    await tester.tap(find.text('Change password'));
    await tester.pumpAndSettle();
    expect(find.text('At least 10 characters, with a number.'), findsOneWidget);
    Future<void> type(String current, String chosen, String again) async {
      for (final (at, text) in [current, chosen, again].indexed) {
        await tester.enterText(find.byType(TextField).at(at), text);
      }
      await tester.pump();
    }

    bool canSave() =>
        tester.widget<BarButton>(find.widgetWithText(BarButton, 'Save')).onPressed != null;
    expect(canSave(), isFalse);
    await type('wrong', 'short', 'short');
    expect(find.text('The new password doesn’t meet these rules yet.'), findsOneWidget);
    await type('wrong', 'long enough 1', 'long enough 2');
    expect(find.text('The new passwords don’t match.'), findsOneWidget);
    await type('long enough 1', 'long enough 1', 'long enough 1');
    expect(find.text('The new password is the same as the current one.'), findsOneWidget);
    expect(canSave(), isFalse);

    // The server says no, and everything typed is still there.
    await type('wrong', 'long enough 1', 'long enough 1');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('That is not your current password.'));
    expect(canSave(), isTrue);
    await type('right', 'long enough 1', 'long enough 1');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('Password changed.'));
    expect(find.widgetWithText(AppBar, 'Security'), findsOneWidget);
    expect(server.password, 'long enough 1');
    await stop(tester);
  });

  testWidgets('what a sign-in service manages is shown but not changed', (tester) async {
    await begin(tester);
    server.directory = true;
    await enter(tester, 'Town Square');
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit profile'));
    await tester.pumpAndSettle();
    // The picture, both names together, the job title, the username and email.
    expect(find.textContaining('Your sign-in service manages this.'), findsNWidgets(5));
    expect(find.text('Change picture'), findsNothing);
    TextField field(int index) => tester.widget(find.byType(TextField).at(index));
    expect([for (var i = 0; i < 4; i++) field(i).readOnly], [true, true, false, true]);
    await tester.enterText(find.byType(TextField).at(2), 'Countess');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => core.me!.profile.nickname == 'Countess');
    expect(server.patched, {'nickname': 'Countess'});

    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Mac OS · Chrome'));
    expect(find.textContaining('You sign in through AD/LDAP'), findsOneWidget);
    expect(find.text('Change password'), findsNothing);
    await stop(tester);
  });

  testWidgets('what notifies the user is changed', (tester) async {
    await begin(tester);
    server.settings = {'push': 'mention', 'mention_keys': 'ada,@ada,deploy', 'desktop': 'all'};
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && (core.me?.notify.toPhones ?? false));
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Notifications'));
    await waitFor(tester, () => shows('Notify me about'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Notify me about'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('All new messages'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('When to notify me'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Always'));
    await tester.pumpAndSettle();
    await reveal(tester, 'My first name');
    await tester.tap(find.text('My first name'));
    await reveal(tester, 'Add a keyword');
    const words = 'release notes, Deploy, on-call';
    await tester.enterText(find.byType(TextField), words);
    // What the server does not take is there to try again.
    await waitFor(tester, () => server.settings!['first_name'] == 'true');
    server.refuses = true;
    await tester.tap(find.byTooltip('Add keyword'));
    await waitFor(tester, () => shows('Not now.'));
    expect(shows(words), isTrue);
    server.refuses = false;
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Add keyword'));
    await waitFor(tester, () => shows('on-call'));
    await tester.tap(find.byTooltip('Remove deploy'));
    await waitFor(tester, () => !shows('deploy') && server.settings!['mention_keys'] != null);
    await waitFor(
      tester,
      () => mapEquals(server.settings, {
        'push': 'all',
        'push_status': 'online',
        'first_name': 'true',
        'mention_keys': 'ada,@ada,release notes,on-call',
        'desktop': 'all',
      }),
    );

    // The session ends while this is open.
    server.ended = true;
    await tester.tap(find.byTooltip('Remove on-call'));
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    await stop(tester);
  });

  testWidgets('a problem is reported with the versions, and nothing of the server', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = Launcher(opened.add);
    await begin(tester);
    await enter(tester);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await reveal(tester, 'About Matty');
    await tester.tap(find.text('About Matty'));
    await tester.pumpAndSettle();
    expect(File('pubspec.yaml').readAsStringSync(), contains('\nversion: $version+'));
    expect(find.text(version), findsOneWidget);
    expect(find.textContaining('Mattermost '), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    await tester.tap(find.text('Report a problem'));
    await tester.pumpAndSettle();
    final report = Uri.parse(opened.single);
    expect((report.host, report.path), ('github.com', '/karyalabs/matty/issues/new'));
    expect(report.queryParameters['diagnostics'], contains('Server: Mattermost '));
    expect(opened.single, isNot(contains(Uri.parse(server.address).host)));

    await tester.tap(find.text('Open source licenses'));
    await tester.pumpAndSettle();
    expect(find.byType(LicensePage), findsOneWidget);
    await stop(tester);
  });

  testWidgets('how things show is changed, here and on another device', (tester) async {
    const display = 'display_settings';
    await begin(tester);
    server
      ..nicknames['bea'] = 'Bumble'
      ..say('bea', 'design', 'That works :)', at: DateTime(2026, 12, 2, 16, 10));
    await enter(tester);
    await openDisplay(tester);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));

    await tester.tap(find.text('Show names as'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Username'));
    await waitFor(tester, () => server.preferences[(display, 'name_format')] == 'username');
    await tester.tap(find.text('Clock'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('24-hour'));
    await waitFor(tester, () => server.preferences[(display, 'use_military_time')] == 'true');
    await reveal(tester, 'Emoticons as emoji');
    await tester.tap(find.text('Emoticons as emoji'));
    await waitFor(
      tester,
      () => server.preferences[(display, 'render_emoticons_as_emoji')] == 'false',
    );
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Home'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('16:10'));
    expect(find.text('bea'), findsWidgets);
    expect(find.textContaining('That works :)', findRichText: true), findsOneWidget);

    // What another device changes shows at once.
    server
      ..prefer(display, 'use_military_time', 'false')
      ..prefer(display, 'name_format', 'nickname_full_name')
      ..prefer(display, 'render_emoticons_as_emoji', 'true');
    await waitFor(tester, () => shows('4:10 PM') && shows('Bumble'));
    expect(find.textContaining('That works 🙂', findRichText: true), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();

    // As the phone is means that the account says nothing.
    await openDisplay(tester);
    expect(find.text('12-hour'), findsOneWidget);
    await tester.tap(find.text('Clock'));
    await tester.pumpAndSettle();
    // The time zone says it too.
    await tester.tap(find.text('Same as phone').last);
    await waitFor(tester, () => !server.preferences.containsKey((display, 'use_military_time')));
    await waitFor(tester, () => find.text('12-hour').evaluate().isEmpty);
    await stop(tester);
  });

  testWidgets('the display settings fit large text on a small phone', (tester) async {
    await begin(tester);
    await enter(tester);
    onSmallPhone(tester);
    await tester.pumpAndSettle();
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await reveal(tester, 'Display');
    await tester.tap(find.text('Display'));
    await tester.pumpAndSettle();
    for (final label in [
      'Show names as',
      'Clock',
      'Collapsed reply threads',
      'Website link previews',
      'Collapse link previews',
      'Emoticons as emoji',
      'Join and leave messages',
      'Group unread channels',
    ]) {
      await reveal(tester, label);
      await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
      await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
      expect(tester.takeException(), isNull);
    }
    await stop(tester);
  });

  testWidgets('what the server decides about how things show is not offered', (tester) async {
    await begin(tester);
    server
      ..namesHere = 'full_name'
      ..namesLocked = true
      ..threadsHere = 'always_on'
      ..previewsHere = false;
    await enter(tester);
    await openDisplay(tester);
    expect(find.text('Clock'), findsOneWidget);
    for (final locked in ['Show names as', 'Collapsed reply threads', 'Website link previews']) {
      expect(find.text(locked), findsNothing);
    }
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await stop(tester);
  });

  testWidgets('a personal access token is made, turned off and deleted', (tester) async {
    await begin(tester);
    server.hasTokens = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && (core.me?.hasTokens ?? false));
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Personal access tokens'));
    await tester.tap(find.text('Personal access tokens'));
    await waitFor(tester, () => shows('No tokens yet.'));
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Nightly report');
    await tester.tap(find.widgetWithText(FilledButton, 'Create'));
    await waitFor(tester, () => shows('secret-token0'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await tester.tap(find.text('Done'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Nightly report'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Turn off'));
    await waitFor(tester, () => shows('Off'));
    await tester.tap(find.text('Nightly report'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => shows('No tokens yet.'));
    expect(server.tokens, isEmpty);
    await stop(tester);
  });
}
