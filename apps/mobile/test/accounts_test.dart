// Signing in and out, and several servers.

import 'dart:async';
import 'dart:io';

import 'package:flutter_secure_storage/flutter_secure_storage.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_web_auth_2_platform_interface/flutter_web_auth_2_platform_interface.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/accounts.dart';
import 'package:matty/conversation.dart';
import 'package:matty/core.dart';
import 'package:matty/home.dart';
import 'package:matty/parts.dart';
import 'package:matty/message.dart';
import 'package:matty/sign_in.dart';
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import 'support.dart';

void main() {
  setUpAll(loadRust);

  testWidgets('someone signs in, comes back and signs out', (tester) async {
    await begin(tester);
    await tester.enterText(find.byType(TextField), 'nowhere');
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => shows('That does not look like a server address.'));

    await findServer(tester);
    await signIn(tester, 'ada', 'wrong');
    await waitFor(tester, () => shows('Wrong email, username or password.'));
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(Shell).evaluate().isNotEmpty && shows('Town Square'));
    expect(find.byType(SignInScreen), findsNothing);

    // Closing the app and opening it again.
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Town Square'));

    final kept = (await const FlutterSecureStorage().read(key: 'accounts'))!;
    final key = core.accounts.current!.key;
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    expect(find.text('Ada Lovelace'), findsOneWidget);
    await reveal(tester, 'Sign out');
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Sign out').last);
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    expect(Directory('${folder.path}/accounts').listSync(), isEmpty);
    await stop(tester);
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);

    // The app closed before signing out was done, and the keychain kept the
    // session.
    await stop(tester);
    await tester.runAsync(() async {
      await File('${folder.path}/accounts/$key.sqlite').create(recursive: true);
      await File('${folder.path}/left/$key').create(recursive: true);
    });
    FlutterSecureStorage.setMockInitialValues({'accounts': kept});
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);
    expect(Directory('${folder.path}/accounts').listSync(), isEmpty);
    expect(Directory('${folder.path}/left').listSync(), isEmpty);
    // It is kept until the server has ended it.
    await waitFor(tester, () => !core.accounts.isEnding);
    expect(await const FlutterSecureStorage().read(key: 'accounts'), isNot(contains('secret')));

    // Nor does a session that makes no sense.
    await stop(tester);
    FlutterSecureStorage.setMockInitialValues({
      'accounts': '{"open":"x","accounts":[{"account":"{}","team":"","expired":false}]}',
    });
    await start(tester);
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);

    // A backup can bring an iPhone the messages of an account without its
    // session. They go, unless they are recent or the keychain has nothing.
    Future<void> restart(String? kept) async {
      await stop(tester);
      FlutterSecureStorage.setMockInitialValues({'accounts': ?kept});
      await start(tester);
      expect(find.byType(ServerScreen), findsOneWidget);
    }

    final old = File('${folder.path}/accounts/old.sqlite');
    final recent = File('${folder.path}/accounts/recent.sqlite');
    await tester.runAsync(() async {
      await old.create(recursive: true);
      await old.setLastModified(DateTime.now().subtract(const Duration(days: 8)));
      await recent.create();
    });
    await restart(null);
    await restart('not what was kept');
    await restart('{"open":null,"accounts":[{"account":"?","team":"","expired":false}]}');
    expect(old.existsSync(), isTrue);
    await restart('{"open":null,"accounts":[]}');
    expect(old.existsSync(), defaultTargetPlatform == .android);
    expect(recent.existsSync(), isTrue);

    // Signing in again is remembered again.
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square'));
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Town Square'));
    await stop(tester);
  }, variant: const TargetPlatformVariant({.iOS, .android}));

  testWidgets('accounts outlast a keychain that cannot be read', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square'));
    await stop(tester);
    final kept = await const FlutterSecureStorage().read(key: 'accounts');
    final keychain = Keychain({'accounts': kept!})..locked = true;
    FlutterSecureStorage.setMockInitialValues(keychain);
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);
    await tester.tap(find.text('Try the demo'));
    await waitFor(tester, () => find.byType(Shell).evaluate().isNotEmpty);
    await stop(tester);

    keychain.locked = false;
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.accounts.all.length == 1);
    await stop(tester);
  });

  /// Signs in on a [server] of its own, and then on another, which is [server]
  /// from then on. Gives the first.
  Future<FakeServer> onTwoServers(WidgetTester tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    final first = server;
    server = (await tester.runAsync(FakeServer.start))!..hasLab = true;
    addTearDown(first.stop);

    // The first stays open until there is a second.
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await press(tester, find.text('Servers'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add a server'));
    await tester.pumpAndSettle();
    expect(find.text('Try the demo'), findsNothing);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isEmpty && core.loaded);
    expect(core.accounts.all, hasLength(2));
    expect(core.accounts.current, core.accounts.all.last);
    expect(shows('Town Square'), isTrue, reason: 'it opens on Home');
    return first;
  }

  /// Opens another server from what the team's name opens, where [at] is its
  /// place there.
  Future<void> choose(WidgetTester tester, int at) async {
    await tester.tap(find.byType(TeamTitle));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(SheetAction, core.accounts.all[at].name).at(at));
    await waitFor(tester, () => core.accounts.current == core.accounts.all[at] && core.loaded);
  }

  /// Opens [one] as a notification does.
  Future<void> show(WidgetTester tester, SavedAccount one) async {
    tester.state<NavigatorState>(find.byType(Navigator).first).popUntil((route) => route.isFirst);
    unawaited(core.show(one));
    await waitFor(tester, () => core.me?.server == one.info.host && core.loaded);
  }

  testWidgets('what is unread on another server shows, and each keeps its own', (tester) async {
    final first = await onTwoServers(tester);
    final [firstOne, secondOne] = core.accounts.all;
    await waitFor(tester, () => core.elsewhere.containsKey(firstOne.key));
    first.say('bea', 'design', 'Did you see this, @ada?', mentions: const ['ada']);
    await waitFor(tester, () => core.mentionsOn(firstOne) > 0);
    expect(
      find.descendant(of: find.byType(TeamTitle), matching: find.byType(MentionBadge)),
      findsOneWidget,
    );

    // What is being written stays on the server it is for. A notification from
    // the other closes the screen and opens that one.
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField), 'Not for the other server');
    await show(tester, firstOne);
    expect(find.byType(Conversation), findsNothing);
    expect(core.drafts, isEmpty);
    await show(tester, secondOne);
    await waitFor(tester, () => core.draft('town', '')?.text == 'Not for the other server');

    // Each keeps the team that was open.
    core.showTeam('lab');
    await waitFor(tester, () => shows('Bench'));
    await choose(tester, 0);
    await waitFor(tester, () => shows('Town Square'));
    await choose(tester, 1);
    await waitFor(tester, () => shows('Bench'));

    // The one shown opens again.
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Bench'));
    await stop(tester);
  });

  testWidgets('a file on its way is not lost when another server opens', (tester) async {
    await onTwoServers(tester);
    final [firstOne, secondOne] = core.accounts.all;
    await waitFor(tester, () => core.sections.isNotEmpty);
    final notes = File('${folder.path}/notes.txt');
    final plan = File('${folder.path}/plan.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    await tester.runAsync(() => plan.writeAsString('The plan.'));
    core.attach('town', '', path: plan.path, name: 'plan.txt');
    await waitFor(tester, () => core.draft('town', '')?.files.length == 1);
    server.holdFiles = Completer();
    core.attach('town', '', path: notes.path, name: 'notes.txt');
    await waitFor(tester, () => core.attached('town', '').length == 2);
    await show(tester, firstOne);
    expect(core.attached('town', ''), isEmpty, reason: 'they are for the other server');
    server.holdFiles = null;
    await show(tester, secondOne);
    await waitFor(tester, () => core.draft('town', '')?.files.length == 2);
    expect([for (final file in core.attached('town', '')) file.name], ['plan.txt', 'notes.txt']);
    await stop(tester);
  });

  testWidgets('of two servers asked for at once the last one stays', (tester) async {
    await onTwoServers(tester);
    final [firstOne, secondOne] = core.accounts.all;
    // Of two asked for at once the last is the one that stays, also when the
    // other takes longer: it has much to delete first.
    await tester.runAsync(() async {
      final opened = Directory('${folder.path}/cache/media/${firstOne.key}/opened');
      await opened.create(recursive: true);
      for (var file = 0; file < 20000; file++) {
        File('${opened.path}/$file').createSync();
      }
    });
    var shown = 0;
    for (final one in [firstOne, secondOne]) {
      unawaited(core.show(one).then((_) => shown++));
    }
    await waitFor(tester, () => shown == 2 && core.loaded);
    expect(core.accounts.current, secondOne);
    core.saveDraft('design', '', 'For the second');
    await waitFor(tester, () => core.draft('design', '')?.text == 'For the second');
    core.saveDraft('design', '', '');
    await waitFor(tester, () => core.draft('design', '') == null);
    await stop(tester);
  });

  testWidgets('what a snack bar offers goes with the server it came up on', (tester) async {
    await onTwoServers(tester);
    server.say('ada', 'design', 'First words');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => core.channels['design']?.last.source == 'First words');
    final id = core.channels['design']!.last.id;
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    await press(tester, find.text('Edit message'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'Second words');
    await tester.pump();
    await tester.tap(find.byTooltip('Save'));
    await waitFor(tester, () => shows('Edited') && find.byTooltip('Save').evaluate().isEmpty);
    await tester.tap(find.text('Edited'));
    await waitFor(tester, () => shows('Restore'));
    await tester.tap(find.text('Restore'));
    await waitFor(tester, () => server.message(id) == 'First words' && shows('Undo'));
    await show(tester, core.accounts.all.first);
    expect(find.text('Undo'), findsNothing);
    await stop(tester);
  });

  testWidgets('links lead to other servers, also when a session ended there', (tester) async {
    final first = await onTwoServers(tester);
    final [firstOne, secondOne] = core.accounts.all;
    final firstHost = firstOne.info.host;
    final secondHost = secondOne.info.host;

    // A link to the other opens there.
    server.say('bea', 'design', 'It is [over there](${first.address}/example/channels/hiring).');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.textContaining('over there').evaluate().isNotEmpty);
    await tester.tapOnText(find.textRange.ofSubstring('over there'));
    await waitFor(tester, () => core.me?.server == firstHost && shows('Message Hiring'));
    await tester.pageBack();
    await tester.pumpAndSettle();
    await show(tester, secondOne);

    // A session that ends does not shut the user out of the other server.
    await stop(tester);
    server.ended = true;
    await start(tester);
    await waitFor(tester, () => shows('Your session ended'));
    expect(find.widgetWithText(TextField, server.address), findsOneWidget);
    await tester.tap(find.text('Go to $firstHost'));
    await waitFor(tester, () => core.me?.server == firstHost && shows('Town Square'));

    // Nor does a link to that one: it opens after signing in again.
    first.say('bea', 'design', 'Or [the other](${server.linkTo('note60')}).');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.textContaining('the other').evaluate().isNotEmpty);
    await tester.tapOnText(find.textRange.ofSubstring('the other'));
    await tester.pumpAndSettle();
    expect(find.byType(ServerScreen), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    expect(find.byType(Conversation), findsOneWidget);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Servers'));
    await tester.pumpAndSettle();
    expect(find.text('Sign in again'), findsOneWidget);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    tester.platformDispatcher.clearTextScaleFactorTestValue();
    await tester.pumpAndSettle();
    final files = Directory('${folder.path}/accounts');
    final second = core.accounts.all.last.key;
    expect(files.listSync().where((file) => file.path.contains(second)), isNotEmpty);
    await tester.tap(find.byTooltip('More for ${core.accounts.all.last.name}').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    expect(find.text('Sign out of $secondHost?'), findsOneWidget);
    await tester.tap(find.text('Sign out'));
    await waitFor(tester, () => !shows(secondHost));
    await waitFor(
      tester,
      () => files.listSync().where((file) => file.path.contains(second)).isEmpty,
    );

    // Signing out of the one shown opens the next.
    server.ended = false;
    await tester.tap(find.text('Add a server'));
    await tester.pumpAndSettle();
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => core.me?.server == secondHost && core.loaded);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await reveal(tester, 'Sign out');
    await tester.tap(find.text('Sign out'));
    await tester.pumpAndSettle();
    final leaving = core.accounts.current!.key;
    await tester.tap(find.text('Sign out').last);
    await waitFor(tester, () => core.me?.server == firstHost && shows('Town Square'));
    expect(core.accounts.all, hasLength(1));
    expect(files.listSync().where((file) => file.path.contains(leaving)), isEmpty);
    await stop(tester);
  });

  testWidgets('signing in again ends the session before', (tester) async {
    await begin(tester);
    await enter(tester);
    final before = core.accounts.current!.account;
    final again = before.replaceFirst('secret', 'secret2');
    expect(again, isNot(before));
    await tester.runAsync(() async {
      await core.accounts.add(again);
      expect(core.accounts.isEnding, isTrue);
      await core.endSessions();
    });
    expect(server.signOuts, 1);
    expect(core.accounts.isEnding, isFalse);
    expect(core.accounts.all, hasLength(1));

    // An iPhone keeps the session of an app that is deleted. Installed again,
    // it starts over and ends that one.
    await tester.runAsync(() async {
      await core.accounts.add(before);
      await core.accounts.save();
    });
    await stop(tester);
    await tester.runAsync(() => Directory('${folder.path}/accounts').delete(recursive: true));
    await start(tester);
    expect(find.byType(ServerScreen), findsOneWidget);
    await waitFor(tester, () => !core.accounts.isEnding);
    expect(server.signOuts, 2);
    await stop(tester);
  });

  testWidgets("someone signs in with the company's directory", (tester) async {
    await begin(tester);
    server.ldap = true;
    await findServer(tester);
    expect(find.text('Forgot password?'), findsOneWidget);
    await signIn(tester, 'ada', 'wrong');
    await waitFor(tester, () => shows('Wrong email, username or password.'));
    expect(server.ldapOnly, isFalse);

    await tester.tap(find.text('Other ways to sign in'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Use your AD/LDAP account'));
    await tester.pumpAndSettle();
    expect(find.text('Wrong email, username or password.'), findsNothing);
    expect(find.text('AD/LDAP username'), findsOneWidget);
    expect(find.text('Forgot password?'), findsNothing);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await signIn(tester, 'ada', 'wrong');
    await waitFor(tester, () => shows('Wrong AD/LDAP username or password.'));
    expect(server.ldapOnly, isTrue);

    // With nothing beside the directory there is nothing to choose.
    await tester.pageBack();
    await tester.pumpAndSettle();
    server.ownAccounts = false;
    await findServer(tester);
    expect(find.text('AD/LDAP username'), findsOneWidget);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => find.byType(Shell).evaluate().isNotEmpty && shows('Town Square'));
    expect(server.ldapOnly, isTrue);
    await stop(tester);
  });

  testWidgets('multi-factor authentication is set up, where the server wants it first too', (
    tester,
  ) async {
    await begin(tester);
    server
      ..mfa = true
      ..mfaRequired = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Set up'));
    await tester.tap(find.text('Set up'));
    await waitFor(tester, () => shows('JBSW Y3DP EHPK 3PXP JBSW Y3DP EHPK 3PXP'));
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    expect(
      core.mfaKey!.link,
      allOf(startsWith('otpauth://totp/'), contains(':ada?secret=JBSWY3DPEHPK3PXP')),
    );
    final turnOn = find.widgetWithText(FilledButton, 'Turn on');
    await tester.tap(turnOn);
    await tester.pumpAndSettle();
    expect(find.text('Enter the 6-digit code from your authenticator app.'), findsOneWidget);
    await tester.enterText(find.byType(TextField), '000000');
    await tester.tap(turnOn);
    await waitFor(
      tester,
      () => shows("The server didn't accept that code. Enter the one your app shows now."),
    );
    await tester.enterText(find.byType(TextField), '123456');
    await tester.tap(turnOn);
    await waitFor(tester, () => shows('Town Square'));

    // Someone who used the server before keeps what the phone has.
    server.mfaOn = false;
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Set up') && shows('Town Square'));

    // Where the server only offers it, it can be turned off again.
    server
      ..mfaOn = true
      ..mfaRequired = false;
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Town Square') && core.me?.mfa == .on_);
    await tester.tap(find.text('You'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Security'));
    await waitFor(tester, () => shows('Multi-factor authentication'));
    await tester.tap(find.text('Multi-factor authentication'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Turn off'));
    await waitFor(tester, () => shows('Off'));
    expect(server.mfaOn, isFalse);
    await stop(tester);
  });

  testWidgets('a code is asked for and checked', (tester) async {
    await begin(tester);
    await findServer(tester);
    await signIn(tester, 'mfa', 'right');
    await waitFor(tester, () => find.byType(CodeScreen).evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField), '000000');
    await waitFor(tester, () => shows('That code is not right. Enter the one your app shows now.'));
    await tester.enterText(find.byType(TextField), '123456');
    await waitFor(tester, () => shows('Town Square'));
    await stop(tester);
  });

  testWidgets('the server\'s own page signs someone in', (tester) async {
    final browser = Browser();
    FlutterWebAuth2Platform.instance = browser;
    await begin(tester);
    await findServer(tester);
    Future<void> gitLab() async {
      await tester.tap(find.text('Other ways to sign in'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Continue with GitLab'));
    }

    // Closing the page is not a problem to report.
    browser.answer = (_) => throw PlatformException(code: 'CANCELED');
    await gitLab();
    await tester.pumpAndSettle();
    expect(find.byType(SignInScreen), findsOneWidget);
    expect(find.textContaining('did not'), findsNothing);

    // An answer to something this app did not ask is not taken.
    browser.answer = (_) =>
        'mattermost://localhost/login/desktop?client_token=x&server_token=handed';
    await gitLab();
    await waitFor(tester, () => shows("The server didn't accept the browser sign-in. Try again."));
    expect(find.byType(Shell), findsNothing);

    browser.answer = (asked) {
      final token = asked.queryParameters['desktop_token'];
      return 'mattermost://localhost/login/desktop?client_token=$token&server_token=handed';
    };
    await gitLab();
    await waitFor(tester, () => shows('Town Square'));
    await stop(tester);
  });

  testWidgets('the sign-in screens fit large text', (tester) async {
    await begin(tester, small: true);
    expect(tester.takeException(), isNull);
    await tester.enterText(find.byType(TextField), server.address);
    await tester.ensureVisible(find.text('Continue'));
    await tester.pump();
    await tester.tap(find.text('Continue'));
    await waitFor(tester, () => find.byType(SignInScreen).evaluate().isNotEmpty);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    expect(tester.takeException(), isNull);
    await stop(tester);
  });

  testWidgets('a link from another app opens its place and does nothing else', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = Launcher(opened.add);
    await begin(tester);
    final here = Uri.parse(server.address).authority;
    Future<void> arrive(String link) => tester.binding.handlePushRoute(link);

    // Nobody is signed in yet.
    await arrive('mattermost://$here/example/pl/note60');
    await waitFor(tester, () => shows('The link you opened is on this server'));
    final address = tester.widget<TextField>(find.byType(TextField).last).controller!.text;
    expect(address, endsWith(here));
    await tester.pageBack();
    await tester.pumpAndSettle();

    await enter(tester);
    await arrive('mattermost://$here/example/pl/note60');
    await waitFor(
      tester,
      () => shows('Hiring') && shows('The candidate we all liked can start in March.'),
    );

    // The next one closes what is open.
    await arrive('matty://$here/example/channels/design');
    await waitFor(
      tester,
      () => find.byType(Conversation).evaluate().length == 1 && shows('Build 1842'),
    );
    await arrive('matty://$here/example/messages/@cyd');
    await waitFor(tester, () => shows('Cyd Moreau') && shows('Message'));
    expect(find.byType(Conversation), findsNothing);
    await tester.tapAt(const Offset(20, 20));
    await tester.pumpAndSettle();

    // Joining is still up to the user.
    await arrive('matty://$here/example/channels/lunch');
    await waitFor(tester, () => shows('Join Lunch?'));
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();

    // Neither a sign-in nor any other page or program opens.
    for (final link in [
      'mattermost://$here/login/desktop?client_token=a&server_token=b',
      'matty://$here/login/desktop?client_token=a&server_token=b',
      'matty://$here/api/v4/users/logout',
      'https://example.com/launch',
      '/example/pl/note60',
    ]) {
      await arrive(link);
      await tester.pumpAndSettle();
      expect(find.byType(Conversation), findsNothing, reason: link);
      expect(find.byType(SnackBar), findsNothing, reason: link);
      expect(core.stage, Stage.open, reason: link);
    }
    expect(opened, isEmpty);
    await stop(tester);
  });
}
