import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'form.dart';
import 'lists.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Asks where a message goes and for a comment, and sends it there. One that
/// is not public can only go back to where it is.
Future<void> forwardMessage(BuildContext context, String postId) async {
  final screen = switch (rust.forwardPlace(postId: postId)) {
    ForwardPlace_Home(field0: final home) => ForwardScreen(
      postId,
      name: home.channel.name,
      about: home.reason,
      channel: (_) async => home.channel,
    ),
    ForwardPlace_Anywhere() => ForwardPlaceScreen(postId),
    ForwardPlace_Unknown() => null,
  };
  if (screen == null) {
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(const SnackBar(content: Text('Open the message in its channel to forward it.')));
    return;
  }
  await Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));
}

/// Picks a channel or a person to forward a message to.
class const ForwardPlaceScreen(final String postId, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => PlaceScreen(
    title: 'Forward to',
    onPick: (name, channel) async {
      final sent = await Navigator.push<bool>(
        context,
        MaterialPageRoute(
          builder: (_) => ForwardScreen(postId, name: name, channel: channel),
        ),
      );
      if (sent == true && context.mounted) Navigator.pop(context);
    },
  );
}

/// Takes a message, or its thread, to a channel or a person the user picks.
Future<void> moveMessage(BuildContext context, PostRow post, Moves what) => Navigator.push<void>(
  context,
  MaterialPageRoute(fullscreenDialog: true, builder: (_) => MovePlaceScreen(post, what)),
);

/// Picks where a message or its thread goes.
class const MovePlaceScreen(final PostRow post, final Moves what, {super.key})
    extends StatelessWidget {
  Future<void> _move(
    BuildContext context,
    String name,
    Future<ChannelRow?> Function(BuildContext) channel,
  ) async {
    final core = Core.read(context);
    final workspace = core.workspace;
    final thread = what == .thread;
    final sure = await confirm(
      context,
      title: thread ? 'Move thread to $name?' : 'Move message to $name?',
      text: thread
          ? 'The message and all of its replies move there, and a note here links to where it '
                'went. Who can read it can change.'
          : 'It is sent there as a new message and deleted here.',
      action: 'Move',
      danger: false,
    );
    if (!sure || !context.mounted || core.workspace != workspace) return;
    final to = await channel(context);
    if (to == null || !context.mounted || core.workspace != workspace) return;
    final messenger = ScaffoldMessenger.of(context);
    Navigator.pop(context);
    void move() => rust.moveMessage(postId: post.id, channelId: to.id, what: what);
    // The server says nothing when it moved a thread, and why when it did not.
    if (thread) return move();
    if (await core.answer(core.messagesMoved.stream, move) == null) return;
    messenger
      ..hideCurrentSnackBar()
      ..showSnackBar(SnackBar(content: Text('Moved to $name')));
  }

  @override
  Widget build(BuildContext context) => PlaceScreen(
    title: 'Move to',
    except: post.channelId,
    onPick: (name, channel) => _move(context, name, channel),
  );
}

/// Picks a channel or a person.
class const PlaceScreen({
  super.key,
  required final String title,

  /// Told what the place is called, and how to get it: the server may have to
  /// make it.
  required final void Function(String name, Future<ChannelRow?> Function(BuildContext) channel)
  onPick,

  /// The channel it is in already.
  final String? except,

  /// What goes there is not ready yet.
  final bool busy = false,

  /// Something to show above the places.
  final Widget? above,
}) extends StatefulWidget {
  @override
  State<PlaceScreen> createState() => _PlaceScreenState();
}

class _PlaceScreenState extends State<PlaceScreen> with Waits {
  /// As they were when the screen opened, so that no row moves.
  late final List<ChannelRow> _channels;
  String _filter = '';

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    final all = {
      for (final channel
          in core.sections.expand((section) => section.channels).followedBy(core.messages))
        if (channel.id != widget.except) channel.id: channel,
    };
    _channels = all.values.toList()..sort((a, b) => b.lastPostAt.compareTo(a.lastPostAt));
    rust.loadPeople();
  }

  @override
  Widget build(BuildContext context) {
    final channels = _channels.named(_filter);
    final known = {for (final channel in _channels) ?channel.userId};
    // Those the user has not written with yet.
    final everyone = Core.of(context).people;
    final people = _filter.isEmpty || everyone == null
        ? const <PersonRow>[]
        : everyone.where((person) => !known.contains(person.id)).named(_filter);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.title),
        actions: [
          if (widget.busy)
            const Padding(
              padding: .symmetric(horizontal: 16),
              child: SizedBox.square(
                dimension: 20,
                child: CircularProgressIndicator.adaptive(semanticsLabel: 'Opening'),
              ),
            ),
        ],
      ),
      body: Column(
        children: [
          ?widget.above,
          SearchBox(
            'Search channels and people',
            onChanged: (text) {
              setState(() => _filter = text.toLowerCase());
              findPeople(text);
            },
          ),
          Expanded(
            child: channels.isEmpty && everyone == null
                ? waiting()
                : channels.isEmpty && people.isEmpty
                ? const EmptyNote('No channel or person has that name.')
                : ListView.builder(
                    keyboardDismissBehavior: .onDrag,
                    padding: rowsPadding(context),
                    itemCount: channels.length + people.length,
                    itemBuilder: (context, index) {
                      if (index >= channels.length) {
                        final person = people[index - channels.length];
                        return PersonTile(
                          person,
                          onTap: () => widget.onPick(
                            person.name,
                            (context) => directWith(context, person.id),
                          ),
                        );
                      }
                      final channel = channels[index];
                      return _PlaceTile(
                        channel,
                        onTap: () => widget.onPick(channel.name, (_) async => channel),
                      );
                    },
                  ),
          ),
        ],
      ),
    );
  }
}

class const _PlaceTile(final ChannelRow channel, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final ChannelRow(:kind, :name, :userId, :presence) = channel;
    return ListTile(
      minTileHeight: 60,
      leading: userId != null
          ? PresenceAvatar(userId: userId, name: name, presence: presence, size: 40)
          : SizedBox.square(
              dimension: 40,
              child: Icon(switch (kind) {
                .private => LucideIcons.lock,
                .group => LucideIcons.users,
                _ => LucideIcons.hash,
              }, size: 20),
            ),
      title: Text(name, style: TextTheme.of(context).bodyLarge),
      onTap: onTap,
    );
  }
}

/// Asks for a comment and forwards a message.
class const ForwardScreen(
  final String postId, {
  super.key,

  /// What the place it goes to is called.
  required final String name,
  final String about = 'The message shows there as a quoted card, under your comment.',

  /// Gives the place, which the server may have to make.
  required final Future<ChannelRow?> Function(BuildContext) channel,
}) extends StatefulWidget {
  @override
  State<ForwardScreen> createState() => _ForwardScreenState();
}

class _ForwardScreenState extends State<ForwardScreen> with ForAccount {
  final _comment = TextEditingController();
  bool _sending = false;

  @override
  void dispose() {
    _comment.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    if (!mayGo('Forward it again.')) return;
    setState(() => _sending = true);
    final channel = await widget.channel(context);
    final stays = mayGo('Forward it again.');
    if (!mounted) return;
    if (channel == null || !stays) return setState(() => _sending = false);
    rust.forwardMessage(
      account: account,
      postId: widget.postId,
      channelId: channel.id,
      comment: _comment.text,
    );
    ScaffoldMessenger.of(context)
        .showSnackBar(SnackBar(content: Text('Forwarded to ${widget.name}')));
    Navigator.pop(context, true);
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: Text('Forward to ${widget.name}', overflow: .ellipsis),
      bottom: const BarLine(),
    ),
    body: ListView(
      keyboardDismissBehavior: .onDrag,
      padding: pagePadding(context),
      children: [
        LabeledField(
          label: 'Comment (optional)',
          controller: _comment,
          note: widget.about,
          long: true,
          sentences: true,
          autofocus: true,
        ),
        const SizedBox(height: 24),
        MainButton('Forward', busy: _sending, onPressed: _send),
      ],
    ),
  );
}
