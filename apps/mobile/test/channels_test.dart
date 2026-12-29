// Channels and what may be done with them.

import 'dart:async';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:matty/bookmarks.dart';
import 'package:matty/conversation.dart';
import 'package:matty/home.dart';
import 'package:matty/message.dart';
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import 'support.dart';

void main() {
  setUpAll(loadRust);

  testWidgets('typing shows, a channel is changed, and the last team opens again', (tester) async {
    await begin(tester);
    server.hasLab = true;
    await enter(tester, 'Town Square');

    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    server.type('bea', 'town');
    await waitFor(tester, () => shows('Bea Ortiz is typing…'));
    server.type('cyd', 'town');
    await waitFor(tester, () => shows('Bea Ortiz and Cyd Moreau are typing…'));
    server.say('bea', 'town', 'All done @ada.', mentions: ['ada']);
    await waitFor(tester, () => shows('Cyd Moreau is typing…'));
    await tester.pump(const Duration(seconds: 5));
    expect(find.textContaining('typing'), findsNothing);

    // A screen reader says it once, and only the last of many.
    List<String> said() => [for (final one in tester.takeAnnouncements()) one.message];
    expect(said(), ['Bea Ortiz: All done @ada.']);
    for (final text in ['One', 'Two', 'Three']) {
      server.say('bea', 'town', text);
    }
    server.say('ada', 'town', 'From my computer');
    await waitFor(tester, () => shows('From my computer'));
    await tester.pump(const Duration(seconds: 5));
    expect(said(), ['Bea Ortiz: Three']);

    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    server.say('bea', 'town', 'Not on screen');
    await waitFor(tester, () => core.channels['town']!.last.source == 'Not on screen');
    await tester.pump(const Duration(seconds: 5));
    await mute(tester);
    await waitFor(
      tester,
      () => core.sections.first.channels.any((row) => row.id == 'town' && row.muted),
    );
    expect(shows('Mute'), isFalse);

    await tester.tap(find.text('Favorite'));
    await waitFor(tester, () => core.sections.first.title == 'Favorites');
    expect(core.sections.first.channels.single.name, 'Town Square');
    await tester.tap(find.text('Favorited'));
    await waitFor(tester, () => core.sections.first.title == 'Channels' && shows('Favorite'));

    await tester.tap(find.text('Edit'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'Taken');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.textContaining('That name is taken').evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField).first, 'Plaza');
    await tester.enterText(find.byType(TextField).at(1), 'Everything for everyone');
    await tester.enterText(find.byType(TextField).last, '**Lunch** is at one');
    await tester.pump();
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => find.text('Edit channel').evaluate().isEmpty);
    expect(shows('Plaza'), isTrue);
    expect(shows('Everything for everyone'), isTrue);
    expect(find.text('Lunch is at one', findRichText: true), findsOneWidget);
    // Nobody can leave a team's first channel, or be removed from it.
    expect(shows('Leave channel'), isFalse);
    expect(shows('Archive channel'), isFalse);
    await reveal(tester, 'Members');
    await tester.tap(find.text('Members'));
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    expect(shows('Message'), isTrue);
    expect(shows('Remove from channel'), isFalse);
    await tester.tap(find.text('Message'));
    await waitFor(tester, () => find.text('Message Bea Ortiz').evaluate().isNotEmpty);
    await home(tester);

    expect(said(), isEmpty);
    expect(tester.getSemantics(find.widgetWithText(ChannelTile, 'Plaza')).value, 'Muted');
    await tester.tap(find.text('Lab'));
    await waitFor(tester, () => shows('Bench'));
    await stop(tester);
    await start(tester);
    await waitFor(tester, () => shows('Bench'));
    expect(shows('Plaza'), isFalse);
    await stop(tester);
  });

  testWidgets('a channel says what it notifies the phone about', (tester) async {
    await begin(tester);
    server.settings = {'push': 'all'};
    await enter(tester);
    await tester.tap(find.text('Design'));
    await waitFor(
      tester,
      () => core.about['design'] != null && shows('The new icons are ready for a look.'),
    );
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await waitFor(tester, () => shows('All new messages'));
    await tester.tap(find.text('Notifications'));
    await tester.pumpAndSettle();
    bool chosen(String name) =>
        tester.widget<ListTile>(find.widgetWithText(ListTile, name)).selected;
    expect(chosen('My default (All new messages)'), isTrue);
    // Everything notifies, so there is nothing to ask about replies.
    expect(shows('Replies in threads I follow'), isFalse);

    await tester.tap(find.text('Mentions and direct messages'));
    await tester.pump();
    expect(chosen('Mentions and direct messages'), isTrue);
    await waitFor(tester, () => shows('Replies in threads I follow'));
    expect(server.notify('design')['push'], 'mention');
    final [replies, everyone, follow] = [
      for (final title in [
        'Replies in threads I follow',
        'Ignore @channel, @here and @all',
        'Follow all new threads',
      ])
        find.widgetWithText(SwitchListTile, title),
    ];
    bool isOn(Finder setting) => tester.widget<SwitchListTile>(setting).value;
    expect([replies, everyone, follow].map(isOn), [true, false, false]);
    for (final setting in [replies, everyone, follow]) {
      await tester.tap(setting);
      await tester.pump();
    }
    await waitFor(tester, () => core.about['design']!.notify.followThreads);
    expect([replies, everyone, follow].map(isOn), [false, true, true]);
    expect(server.notify('design'), {
      'mark_unread': 'all',
      'push': 'mention',
      'push_threads': 'mention',
      'ignore_channel_mentions': 'on',
      'channel_auto_follow_threads': 'on',
    });

    await tester.tap(find.text('My default (All new messages)'));
    await waitFor(tester, () => core.about['design']!.notify.level == null);
    expect(server.notify('design')['push'], 'default');

    // Muted, none of it counts.
    await tester.pageBack();
    await tester.pumpAndSettle();
    await mute(tester);
    await waitFor(tester, () => shows('Muted'));
    await tester.tap(find.text('Notifications'));
    await tester.pumpAndSettle();
    expect(find.textContaining('This channel is muted'), findsOneWidget);
    await tester.tap(find.text('Nothing'));
    await tester.pump();
    expect(chosen('Nothing'), isFalse);
    expect(server.notify('design')['push'], 'default');
  });

  testWidgets('a channel keeps bookmarks', (tester) async {
    final opened = <String>[];
    UrlLauncherPlatform.instance = Launcher(opened.add);
    await begin(tester);
    server.keepBookmarks();
    await enter(tester, 'Town Square');
    await tester.tap(find.text('Design'));
    await waitFor(tester, () => shows('Style guide') && shows('Launch plan'));
    final top = tester.getTopLeft(find.byType(Message).last);
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));
    await expectLater(tester, meetsGuideline(labeledTapTargetGuideline));
    await tester.tap(find.text('Style guide'));
    await tester.pumpAndSettle();
    expect(opened, ['https://example.com/style']);

    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await reveal(tester, 'Bookmarks');
    await tester.tap(find.text('Bookmarks'));
    await tester.pumpAndSettle();
    await expectLater(tester, meetsGuideline(iOSTapTargetGuideline));

    // Adding one: the address is made whole, and its site is its name.
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('A link'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'not a link');
    await tester.tap(find.text('Add'));
    await tester.pumpAndSettle();
    expect(find.text('Enter a web address, such as example.com.'), findsOneWidget);
    await tester.enterText(find.byType(TextField).first, 'docs.example.com/start');
    await tester.tap(find.text('Add'));
    await waitFor(tester, () => shows('docs.example.com'));
    expect(server.bookmarks['design']!.last['link_url'], 'https://docs.example.com/start');

    await tester.tap(find.byTooltip('More for docs.example.com'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Edit bookmark'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).last, 'Start here');
    await tester.tap(find.text('Save'));
    await waitFor(tester, () => shows('Start here'));

    // To the top of the list.
    List<Object?> names() => [for (final row in server.bookmarks['design']!) row['display_name']];
    final grip = find.byIcon(LucideIcons.gripVertical);
    final drag = await tester.startGesture(tester.getCenter(grip.last));
    await tester.pump(const Duration(milliseconds: 100));
    for (var step = 0; step < 10; step++) {
      await drag.moveBy(const Offset(0, -30));
      await tester.pump(const Duration(milliseconds: 50));
    }
    await drag.up();
    await waitFor(tester, () => names().first == 'Start here');
    expect(
      tester.getCenter(find.text('Start here')).dy,
      lessThan(tester.getCenter(find.text('Style guide')).dy),
    );

    await tester.tap(find.byTooltip('More for Launch plan'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete bookmark'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Delete'));
    await waitFor(tester, () => server.bookmarks['design']!.length == 3 && !shows('Launch plan'));

    // The messages stay where they were.
    for (var back = 0; back < 2; back++) {
      await tester.pageBack();
      await tester.pumpAndSettle();
    }
    expect(shows('Start here'), isTrue);
    expect(tester.getTopLeft(find.byType(Message).last), top);

    // A file, straight from the phone.
    final notes = File('${folder.path}/notes.txt');
    await tester.runAsync(() => notes.writeAsString('Bring the plans.'));
    unawaited(
      Navigator.push(
        tester.element(find.byType(Conversation)),
        MaterialPageRoute<void>(
          builder: (_) => BookmarkScreen('design', file: (path: notes.path, name: 'notes.txt')),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Add'));
    await waitFor(tester, () => names().contains('notes.txt') && shows('notes.txt'));

    // At twice the size on a small phone.
    onSmallPhone(tester);
    await tester.pumpAndSettle();
    unawaited(
      Navigator.push(
        tester.element(find.byType(Conversation)),
        MaterialPageRoute<void>(builder: (_) => const BookmarksScreen('design')),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('More for Start here'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('Edit bookmark'));
    await tester.tap(find.text('Edit bookmark'));
    await tester.pumpAndSettle();
    await stop(tester);
  });

  testWidgets('what the user may not do is not offered', (tester) async {
    await begin(tester);
    server.denied.addAll(['add_reaction', 'edit_post', 'create_public_channel']);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded && !core.rights.createPublic);
    await tester.tap(find.text('Town Square'));
    await waitFor(tester, () {
      final posts = core.channels['town'] ?? const [];
      return shows('See you there.') && posts.every((post) => !post.canReact && !post.canEdit);
    });
    await tester.longPress(
      find.ancestor(
        of: find.textContaining('See you there.', findRichText: true),
        matching: find.byType(Message),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byTooltip('More emoji'), findsNothing);
    expect(shows('Edit message'), isFalse);
    expect(shows('Pin to channel') && shows('Delete message'), isTrue);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.pageBack();
    await tester.pumpAndSettle();

    // Only private channels can be made.
    await add(tester, 'Create channel');
    await tester.pumpAndSettle();
    final private = tester.widget<SwitchListTile>(find.byType(SwitchListTile));
    expect((private.value, private.onChanged), (true, null));
    await stop(tester);
  });

  testWidgets('a guest neither browses nor creates channels', (tester) async {
    await begin(tester);
    server.denied.addAll([
      'create_public_channel',
      'create_private_channel',
      'join_public_channels',
    ]);
    await findServer(tester);
    await signIn(tester, 'ada', 'right');
    await waitFor(tester, () => shows('Town Square') && core.loaded && !core.rights.browse);
    await tester.tap(find.byTooltip('Add'));
    await tester.pumpAndSettle();
    expect(shows('New message'), isTrue);
    expect(shows('Browse channels') || shows('Create channel'), isFalse);
    await stop(tester);
  });

  testWidgets('channels are joined, created, filled and left', (tester) async {
    await begin(tester);
    await enter(tester, 'Town Square');
    await browse(tester);
    expect(find.text('Joined'), findsNWidgets(3));
    expect(find.text('Join'), findsNWidgets(2));
    expect(shows('2 members · Who is eating where'), isTrue);
    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(shows('Lunch'), isTrue);
    await tester.pageBack();
    await waitFor(tester, () => find.text('Joined').evaluate().length == 4);

    // A name that is taken stays, to change it.
    await tester.tap(find.text('Create'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField).first, 'Design');
    await tester.pump();
    await tester.tap(find.text('Create'));
    await waitFor(tester, () => find.textContaining('already exists').evaluate().isNotEmpty);
    await tester.enterText(find.byType(TextField).first, 'Design reviews');
    await tester.tap(find.byType(Switch));
    await tester.pump();
    expect(shows('Only people who are invited can join.'), isTrue);
    await tester.tap(find.text('Create'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);

    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await reveal(tester, 'Members');
    await tester.tap(find.text('Members'));
    await waitFor(tester, () => shows('Ada Lovelace'));
    await tester.tap(find.byTooltip('Add people'));
    await waitFor(tester, () => shows('Bea Ortiz'));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pump();
    // Who was chosen stays when the server does not add them.
    server.refuses = true;
    await tester.tap(find.text('Add 1'));
    await waitFor(tester, () => shows('Not now.'));
    expect(shows('Add 1'), isTrue);
    server.refuses = false;
    await tester.tap(find.text('Add 1'));
    await waitFor(tester, () => shows('Bea Ortiz') && find.text('Add 1').evaluate().isEmpty);

    double top(String name) => tester.getTopLeft(find.text(name)).dy;
    expect(top('Ada Lovelace'), lessThan(top('Bea Ortiz')));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Make channel admin'));
    await waitFor(tester, () => shows('Admin'));
    expect(top('Bea Ortiz'), lessThan(top('Ada Lovelace')));
    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove as channel admin'));
    await waitFor(tester, () => !shows('Admin'));

    await tester.tap(find.text('Bea Ortiz'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove from channel'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Remove'));
    await waitFor(tester, () => !shows('Bea Ortiz') && shows('Ada Lovelace'));

    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Leave channel'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Leave'));
    await waitFor(tester, () => shows('Town Square') && !shows('Design reviews'));
    expect(shows('Lunch'), isTrue);

    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => find.byType(Conversation).evaluate().isNotEmpty);
    expect(find.byType(Composer), findsOneWidget);
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    await reveal(tester, 'Archive channel');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Archive channel'));
    await tester.pumpAndSettle();
    server.say('bea', 'lunch', 'Who has soup?');
    await tester.tap(find.text('Archive'));
    await waitFor(tester, () => shows('Town Square') && !shows('Lunch'));

    // It can still be found and read, and brought back.
    await openSearch(tester);
    await search(tester, 'soup');
    await waitFor(tester, () => shows('Bea Ortiz in Lunch (Archived)'));
    await home(tester);
    await browse(tester);
    await waitFor(tester, () => shows('Support') && shows('Archived'));
    expect(shows('Lunch'), isFalse);
    await tester.tap(find.text('Archived'));
    await tester.pumpAndSettle();
    expect(shows('Support'), isFalse);
    await tester.tap(find.text('Lunch'));
    await waitFor(tester, () => shows('Unarchive'));
    expect(shows('Archived channel') && shows('Who has soup?'), isTrue);
    expect(find.byType(Composer), findsNothing);
    await tester.longPress(find.byType(Message).first);
    await tester.pumpAndSettle();
    expect(shows('Save message') && shows('Copy link'), isTrue);
    expect(shows('Pin to channel') || find.byTooltip('More emoji').evaluate().isNotEmpty, isFalse);
    await tester.tapAt(const Offset(10, 10));
    await tester.pumpAndSettle();
    await tester.tap(find.byTooltip('Channel details'));
    await tester.pumpAndSettle();
    expect(shows('Archived channel') && shows('Unarchive channel'), isTrue);
    expect(shows('Mute') || shows('Leave channel') || shows('Edit'), isFalse);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.tap(find.text('Unarchive'));
    await waitFor(tester, () => find.byType(Composer).evaluate().isNotEmpty);

    // What everyone could join becomes private.
    await tester.tap(find.byTooltip('Channel details'));
    await waitFor(tester, () => shows('Public channel'));
    await reveal(tester, 'Convert to private channel');
    await tester.tap(find.text('Convert to private channel'));
    await tester.pumpAndSettle();
    expect(shows('Make Lunch private?'), isTrue);
    await tester.tap(find.text('Make private'));
    await waitFor(tester, () => !shows('Convert to private channel'));
    await tester.drag(find.byType(ListView).last, const Offset(0, 500));
    await tester.pumpAndSettle();
    expect(shows('Private channel'), isTrue);
    await tester.pageBack();
    await tester.pumpAndSettle();
    await tester.pageBack();
    await waitFor(tester, () => shows('No archived channels.'));
    await tester.tap(find.text('All'));
    await waitFor(tester, () => shows('Lunch'));
    await tester.tap(find.text('Support'));
    await waitFor(tester, () => find.byType(ReadOnlyNote).evaluate().isNotEmpty);
    expect(find.byType(Composer), findsNothing);
    await stop(tester);
  });
}
