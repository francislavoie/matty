// Notifications of the phone.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:matty/conversation.dart';
import 'package:matty/sign_in.dart';

import 'support.dart';

void main() {
  setUpAll(loadRust);

  testWidgets('notifications come here, lead to their message and stop', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = Phone(tester);
    await begin(tester);
    server.notifies = true;
    server.notify('hiring')['mark_unread'] = 'mention';
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => server.phone != null && core.loaded);
    final key = core.accounts.open!;
    expect(server.phone, {'token': 'c0ffee', 'sandbox': true, 'account': key});
    expect(phone.asked('badge'), {'count': core.waiting});

    // The icon counts a mention, and not @all in a muted channel.
    final before = core.waiting;
    server
      ..say('bea', 'hiring', 'Hello @all', mentions: const ['ada'])
      ..say('bea', 'design', 'Look, @ada', mentions: const ['ada']);
    await waitFor(
      tester,
      () => core.sections.any(
        (section) => section.channels.any((row) => row.id == 'design' && row.mentions > 0),
      ),
    );
    expect(phone.asked('badge'), {'count': before + 1});

    // Tapped while another conversation is open.
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(phone.asked('showing'), {'account': key, 'channel': 'design', 'root': ''});
    await phone.tap({'account': key, 'channel': 'hiring', 'root': '', 'post': 'note60'});
    final message = find.textContaining('The candidate we all liked', findRichText: true);
    await waitFor(tester, () => message.hitTestable().evaluate().isNotEmpty);
    expect(phone.asked('showing'), {'account': key, 'channel': 'hiring', 'root': ''});
    expect(find.byType(Conversation), findsOneWidget);

    // Signing out where the server does not hear it.
    server.keepsSessions = true;
    unawaited(core.signOut());
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    expect(phone.asked('accounts'), {'keys': <String>[]});
    expect(phone.asked('badge'), {'count': 0});
    expect(phone.calls.map((call) => call.method), contains('unregister'));
    await waitFor(tester, () => core.accounts.isEnding);
    server.keepsSessions = false;
    unawaited(core.endSessions());
    await waitFor(tester, () => !core.accounts.isEnding);
    expect(server.signOuts, isPositive);
    await stop(tester);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('someone who left before allowing notifications gets none', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = Phone(tester)..allowed = Completer();
    await begin(tester);
    server.notifies = true;
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(
      tester,
      () => phone.calls.any((call) => call.method == 'register') && shows('Design'),
    );
    unawaited(core.signOut());
    await waitFor(tester, () => find.byType(ServerScreen).evaluate().isNotEmpty);
    phone.allowed!.complete();
    await waitFor(tester, () => server.signOuts > 0 && !core.accounts.isEnding);
    expect(server.phone, isNull);
    await stop(tester);
    debugDefaultTargetPlatformOverride = null;
  });

  testWidgets('nobody is asked about notifications that cannot come', (tester) async {
    debugDefaultTargetPlatformOverride = .iOS;
    final phone = Phone(tester);
    await begin(tester);
    await enter(tester);
    bool asked() => phone.calls.any((call) => call.method == 'register');
    expect(asked(), isFalse);

    // An admin adds the plugin, which then tries its key with Apple first.
    void comeBack() {
      for (final state in const <AppLifecycleState>[.inactive, .hidden, .inactive, .resumed]) {
        tester.binding.handleAppLifecycleStateChanged(state);
      }
    }

    server
      ..notifies = true
      ..canNotify = false;
    comeBack();
    await waitFor(tester, () => server.askedToNotify == 1);
    expect(asked(), isFalse);
    server.canNotify = true;
    // The first time it may still be hearing that the server cannot.
    for (var tries = 0; server.phone == null && tries < 40; tries++) {
      comeBack();
      await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 100)));
      await tester.pump();
    }
    expect(asked(), isTrue);
    await stop(tester);
    debugDefaultTargetPlatformOverride = null;
  });
}
