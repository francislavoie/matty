import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'channels.dart';
import 'core.dart';
import 'lists.dart';
import 'parts.dart';
import 'sign_in.dart';
import 'src/rust/api/commands.dart' as rust;
import 'src/rust/api/rows.dart';
import 'suggestions.dart';

/// The slash commands of a channel or a thread: those to choose from while one
/// is typed, and the one the server runs.
class Commands extends ChangeNotifier {
  Commands(this._core, this._channel, this._rootId, {required this.onTaken}) {
    _workspace = _core.workspace;
    _events = _core.commands.stream.listen(_take);
  }

  final MattyCore _core;
  final ChannelRow _channel;
  final String _rootId;

  /// Told the line the server took, and a link to follow or nothing.
  final void Function(String line, String goto) onTaken;

  late final StreamSubscription<CoreEvent> _events;

  /// The workspace this is in. Another can open while the screen closes.
  late final int _workspace;

  /// What goes with the text in the box.
  List<rust.CommandRow> rows = const [];
  String? _text;

  /// The line the server runs or refused, and why it did.
  String _line = '';
  bool running = false;
  String? problem;

  /// Told with every change of the text, and null when the user leaves the box.
  void typed(String? text) {
    if (text == _text) return;
    _text = text;
    final isCommand = text != null && text.startsWith('/') && _core.workspace == _workspace;
    if (!isCommand && rows.isEmpty && problem == null) return;
    if (text != null && text.trim() != _line) problem = null;
    rows = isCommand
        ? rust.commandsFor(channelId: _channel.id, rootId: _rootId, text: text)
        : const [];
    notifyListeners();
  }

  void _take(CoreEvent event) {
    switch (event) {
      case CoreEvent_Commands(:final channelId, :final rootId)
          when channelId == _channel.id && rootId == _rootId && event.text == _text:
        rows = joined(rows, event.rows, (row) => row.line);
        notifyListeners();
      case CoreEvent_CommandRan(:final channelId, :final rootId)
          when channelId == _channel.id && rootId == _rootId && running:
        running = false;
        problem = event.problem;
        notifyListeners();
        if (problem == null) onTaken(_line, event.goto);
      case _:
        break;
    }
  }

  /// Does what a line says: a message goes to [post], and a command runs.
  /// False when it has to stay in the box, for now or until the server has
  /// taken it.
  bool send(BuildContext context, String text, bool Function(String text) post) {
    void open(Widget screen) =>
        unawaited(Navigator.push(context, MaterialPageRoute<void>(builder: (_) => screen)));
    final step = rust.sendLine(
      account: _core.account,
      channelId: _channel.id,
      rootId: _rootId,
      text: text,
    );
    if (step case rust.SendStep_Message(:final text)) {
      return post(text);
    }
    // The session ended just now.
    if (step == null) return false;
    if (step is rust.SendStep_Wait) {
      _line = text.trim();
      running = true;
      problem = null;
      rows = const [];
      notifyListeners();
      return false;
    }
    _core.saveDraft(_channel.id, _rootId, '');
    switch (step) {
      case rust.SendStep_Done(:final said):
        say(context, said);
      case rust.SendStep_Search(:final terms):
        open(SearchScreen(terms));
      case rust.SendStep_Settings():
        _core.showTab(MattyCore.youTab);
        Navigator.popUntil(context, (route) => route.isFirst);
      case rust.SendStep_SignOut():
        unawaited(signOut(context));
      case rust.SendStep_Leave():
        unawaited(leaveChannel(context, _core.latest(_channel)));
      case rust.SendStep_EditChannel():
        open(EditChannelScreen(_core.latest(_channel)));
      case rust.SendStep_Message() || rust.SendStep_Wait():
        break;
    }
    return true;
  }

  @override
  void dispose() {
    _events.cancel();
    super.dispose();
  }
}

/// The commands to choose from.
class const CommandList(
  final List<rust.CommandRow> rows, {
  super.key,
  required final ValueChanged<String> onPick,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => ChoiceList(
    count: rows.length,
    first: rows.firstOrNull?.line,
    itemBuilder: (context, index) {
      final rust.CommandRow(:line, :hint, :description) = rows[index];
      return ChoiceRow(title: line, hint: hint, detail: description, onTap: () => onPick(line));
    },
  );
}
