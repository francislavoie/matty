import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart' hide FormField;

import 'core.dart';
import 'form.dart';
import 'integrations.dart';
import 'parts.dart';
import 'src/rust/api/hooks.dart' as rust;
import 'src/rust/api/integrations.dart';

/// What the screens say about each kind.
extension on rust.IntegrationKind {
  IconData get icon => switch (this) {
    .incoming => LucideIcons.webhook,
    .outgoing => LucideIcons.send,
    .commands => LucideIcons.squareSlash,
    .bots => LucideIcons.bot,
    .apps => LucideIcons.keyRound,
    .connections => LucideIcons.link,
  };

  String get title => switch (this) {
    .incoming => 'Incoming webhooks',
    .outgoing => 'Outgoing webhooks',
    .commands => 'Slash commands',
    .bots => 'Bot accounts',
    .apps => 'OAuth apps',
    .connections => 'OAuth connections',
  };

  /// One of them, after "Add" or "Edit".
  String get one => switch (this) {
    .incoming => 'incoming webhook',
    .outgoing => 'outgoing webhook',
    .commands => 'slash command',
    .bots => 'bot account',
    .apps => 'OAuth app',
    .connections => 'OAuth connection',
  };

  String get about => switch (this) {
    .incoming => 'Anything that sends a post to its URL shows up in the channel.',
    .outgoing => "Posts that match are sent to your app's URLs, and its answer is posted back.",
    .commands => "Typing the command sends it, and what follows it, to your app's URL.",
    .bots => 'A bot is an account integrations sign in as. Posts it makes show a BOT tag.',
    .apps => 'Lets another app sign people in with their Mattermost account.',
    .connections =>
      'Outgoing webhooks and slash commands that call one of its audience URLs get a token from '
          'this service first.',
  };

  String get none => switch (this) {
    .incoming => 'No incoming webhooks yet.',
    .outgoing => 'No outgoing webhooks yet.',
    .commands => 'No custom slash commands yet.',
    .bots => 'No bot accounts yet.',
    .apps => 'No OAuth apps yet.',
    .connections => 'No OAuth connections yet.',
  };

  /// What stops working once one is deleted.
  String get loss => switch (this) {
    .incoming => 'Its URL stops working. Apps that post to it can no longer do so.',
    .outgoing => 'Posts are no longer sent to its URLs.',
    .commands => 'Nobody can use the command anymore.',
    .bots => 'Integrations can no longer sign in as it, until you enable it again.',
    .apps => 'People who signed in with it are signed out of it.',
    .connections => 'Webhooks and commands that use it no longer get a token.',
  };
}

/// Opens the integrations of a team.
Future<void> openIntegrations(BuildContext context, String teamId) {
  final core = Core.read(context);
  if (core.integrations?.teamId != teamId) core.integrations = null;
  return openList(
    context,
    load: () => rust.loadIntegrations(teamId: teamId),
    ready: () => core.integrations != null,
    builder: (_) => IntegrationsScreen(teamId),
  );
}

/// The kinds of integration the server has.
class const IntegrationsScreen(final String teamId, {super.key}) extends StatefulWidget {
  @override
  State<IntegrationsScreen> createState() => _IntegrationsScreenState();
}

class _IntegrationsScreenState extends State<IntegrationsScreen> with Waits {
  @override
  Widget build(BuildContext context) {
    final all = Core.of(context).integrations;
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('Integrations'), bottom: const BarLine()),
      body: all == null
          ? waiting()
          : ListView(
              padding: .only(bottom: 16 + MediaQuery.paddingOf(context).bottom),
              children: [
                Padding(
                  padding: const .all(16),
                  child: switch (all.problem) {
                    final problem? => Problem(problem),
                    null => const Note('Other apps that work with the channels of this team.'),
                  },
                ),
                for (final rust.IntegrationList(:kind, :rows) in all.lists)
                  SettingRow(
                    kind.icon,
                    kind.title,
                    value: rows.isEmpty ? null : '${rows.length}',
                    onTap: () => Navigator.push(
                      context,
                      MaterialPageRoute<void>(
                        builder: (_) => IntegrationScreen(widget.teamId, kind),
                      ),
                    ),
                  ),
              ],
            ),
    );
  }
}

/// The integrations of one kind, to add to them and change them.
class const IntegrationScreen(final String teamId, final rust.IntegrationKind kind, {super.key})
    extends StatefulWidget {
  @override
  State<IntegrationScreen> createState() => _IntegrationScreenState();
}

class _IntegrationScreenState extends State<IntegrationScreen> with ForAccount {
  rust.IntegrationKind get kind => widget.kind;

  void _open(Widget screen) =>
      Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen));

  void _edit([rust.IntegrationRow? row]) =>
      _open(IntegrationEditScreen(widget.teamId, kind, row?.id));

  Future<void> _delete(rust.IntegrationRow row) async {
    final bot = kind == .bots;
    final sure = await confirm(
      context,
      title: '${bot ? 'Disable' : 'Delete'} ${row.title}?',
      text: kind.loss,
      action: bot ? 'Disable' : 'Delete',
    );
    if (!sure || !mayGo('Nothing was changed.')) return;
    rust.deleteIntegration(account: account, teamId: widget.teamId, kind: kind, id: row.id);
  }

  Future<void> _renew(rust.IntegrationRow row) async {
    final sure = await confirm(
      context,
      title: 'Replace the secret of ${row.title}?',
      text: 'The current secret stops working right away.',
      action: 'Replace secret',
    );
    if (sure && mounted) _open(NewSecretScreen(widget.teamId, kind, row.id));
  }

  void _enable(rust.IntegrationRow row) {
    if (!mayGo('Nothing was changed.')) return;
    rust.enableBot(account: account, teamId: widget.teamId, userId: row.id);
  }

  void _show(rust.IntegrationRow row) => showActions(context, row.title, [
    if (row.off)
      (LucideIcons.circleCheck, 'Enable', () => _enable(row))
    else ...[
      (LucideIcons.pencil, 'Edit', () => _edit(row)),
      if (kind == .bots) ...[
        (
          LucideIcons.keyRound,
          'Create token',
          () => _open(NewSecretScreen(widget.teamId, kind, row.id)),
        ),
        (LucideIcons.circleOff, 'Disable', () => _delete(row)),
      ],
      if (kind == .apps) (LucideIcons.refreshCw, 'New secret', () => _renew(row)),
    ],
  ], last: kind == .bots ? null : ('Delete', () => _delete(row)));

  @override
  Widget build(BuildContext context) {
    final all = Core.of(context).integrations;
    final list = all?.lists.where((list) => list.kind == kind).firstOrNull;
    final rows = list?.rows ?? const [];
    final text = TextTheme.of(context);
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(kind.title),
        bottom: const BarLine(),
        actions: [BarButton('Add', onPressed: _edit)],
      ),
      body: ListView.builder(
        padding: .only(bottom: 16 + MediaQuery.paddingOf(context).bottom),
        itemCount: rows.length + 1,
        itemBuilder: (context, index) {
          if (index == 0) {
            return Column(
              crossAxisAlignment: .stretch,
              children: [
                Padding(padding: const .all(16), child: Note(kind.about)),
                if (all?.problem case final problem?)
                  Padding(padding: const .fromLTRB(16, 0, 16, 16), child: Problem(problem))
                else if (rows.isEmpty)
                  EmptyNote(kind.none),
              ],
            );
          }
          final row = rows[index - 1];
          return ListTile(
            minTileHeight: 60,
            leading: Icon(kind.icon, size: 20, color: quiet),
            title: Text(
              row.title,
              style: row.off ? text.bodyLarge!.copyWith(color: quiet) : text.bodyLarge,
            ),
            subtitle: Text(row.detail, maxLines: 2, overflow: .ellipsis),
            onTap: () => _show(row),
          );
        },
      ),
    );
  }
}

/// Makes an integration, or changes the one with [id].
class const IntegrationEditScreen(
  final String teamId,
  final rust.IntegrationKind kind,
  final String? id, {
  super.key,
}) extends StatefulWidget {
  @override
  State<IntegrationEditScreen> createState() => _IntegrationEditScreenState();
}

class _IntegrationEditScreenState extends State<IntegrationEditScreen> with ForAccount, FillsIn {
  rust.IntegrationMade? _made;
  bool _busy = false;
  bool _checking = false;

  /// Whether the connection got a token, once it was asked.
  bool? _works;

  @override
  void initState() {
    super.initState();
    ask(_fields(const []));
  }

  List<FormField> _fields(List<Filled> filled) => rust.integrationFields(
    teamId: widget.teamId,
    kind: widget.kind,
    id: widget.id,
    filled: filled,
  );

  @override
  void edited() {
    if (_works != null) setState(() => _works = null);
  }

  @override
  void refresh(FormField field) => setState(() => ask(_fields(filled), keep: true));

  Future<void> _send({bool check = false}) async {
    FocusScope.of(context).unfocus();
    if (_busy || _checking || !mayGo('Open its integrations again.')) return;
    var wrong = const <FormProblem>[];
    final answer = Core.read(context).change((number) {
      wrong = rust.saveIntegration(
        account: account,
        teamId: widget.teamId,
        kind: widget.kind,
        id: widget.id,
        filled: filled,
        check: check,
        number: number,
      );
      return wrong.isEmpty;
    });
    show(wrong);
    if (wrong.isNotEmpty) return;
    setState(() {
      _works = null;
      check ? _checking = true : _busy = true;
    });
    final event = await answer;
    if (!mounted) return;
    setState(() {
      _busy = _checking = false;
      if (check) _works = event != null;
      if (!check) _made = event?.made;
    });
    if (!check && event != null && event.made == null) Navigator.pop(context);
  }

  void _token() => Navigator.pushReplacement(
    context,
    MaterialPageRoute<void>(builder: (_) => NewSecretScreen(widget.teamId, widget.kind, _made!.id)),
  );

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: Text('${widget.id == null ? 'Add' : 'Edit'} ${widget.kind.one}'),
      bottom: const BarLine(),
    ),
    body: SingleChildScrollView(
      keyboardDismissBehavior: .onDrag,
      padding: .fromLTRB(16, 16, 16, 16 + MediaQuery.paddingOf(context).bottom),
      child: Column(
        crossAxisAlignment: .stretch,
        spacing: 16,
        children: switch (_made) {
          null => [
            fields(busy: _busy || _checking, autofocus: widget.id == null),
            if (widget.kind == .connections) ...[
              Column(
                crossAxisAlignment: .stretch,
                spacing: 8,
                children: [
                  OutlinedButton(
                    onPressed: _busy || _checking ? null : () => _send(check: true),
                    child: Text(_checking ? 'Asking the token service…' : 'Validate connection'),
                  ),
                  switch (_works) {
                    null => const Note('Asks the token service for a token. Nothing is saved.'),
                    true => const Note('The token service gave a token.'),
                    false => const Problem(
                      "The token service didn't give a token. Check the details.",
                    ),
                  },
                ],
              ),
            ],
            MainButton('Save', busy: _busy, onPressed: _send),
          ],
          _ when widget.kind == .bots => [
            const Text('The bot is ready. Create a token so an integration can sign in as it.'),
            FilledButton(onPressed: _token, child: const Text('Create token')),
            TextButton(onPressed: () => Navigator.pop(context), child: const Text('Done')),
          ],
          final made => [
            ShownOnce(
              switch (widget.kind) {
                .incoming =>
                  'Anyone with this URL can post to the channel, so share it only with the app '
                      'that posts.',
                .outgoing =>
                  'The server sends this token with each post, so your app can check it came from '
                      'Mattermost.',
                .commands =>
                  'The server sends this token with each command, so your app can check it came '
                      'from Mattermost.',
                _ => "Copy the secret now and keep it private. You won't be able to see it again.",
              },
              values: {
                if (widget.kind == .apps) 'Client ID': made.id,
                switch (widget.kind) {
                  .incoming => 'URL',
                  .apps => 'Client secret',
                  _ => 'Token',
                }: made.secret,
              },
            ),
          ],
        },
      ),
    ),
  );
}

/// Gets a token for a bot, or a new secret for an OAuth app, and shows it the
/// one time the server does.
class const NewSecretScreen(
  final String teamId,
  final rust.IntegrationKind kind,
  final String id, {
  super.key,
}) extends StatefulWidget {
  @override
  State<NewSecretScreen> createState() => _NewSecretScreenState();
}

class _NewSecretScreenState extends State<NewSecretScreen> with ForAccount {
  String? _secret;

  @override
  void initState() {
    super.initState();
    unawaited(_ask());
  }

  Future<void> _ask() async {
    final event = await Core.read(context).change((number) {
      rust.newIntegrationSecret(
        account: account,
        teamId: widget.teamId,
        kind: widget.kind,
        id: widget.id,
        number: number,
      );
      return true;
    });
    if (!mounted) return;
    if (event?.made case final made?) return setState(() => _secret = made.secret);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final bot = widget.kind == .bots;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(bot ? 'Create token' : 'New secret'),
        bottom: const BarLine(),
      ),
      body: switch (_secret) {
        null => const Center(child: CircularProgressIndicator.adaptive()),
        final secret => SingleChildScrollView(
          padding: .fromLTRB(16, 16, 16, 16 + MediaQuery.paddingOf(context).bottom),
          child: ShownOnce(
            bot
                ? "Copy this token now. You won't be able to see it again. Anyone with it can sign "
                      'in as the bot, so give it only to the integration.'
                : "Copy this secret now. You won't be able to see it again. The old one stopped "
                      'working, so update your app with it.',
            values: {bot ? 'Token' : 'Client secret': secret},
          ),
        ),
      },
    );
  }
}
