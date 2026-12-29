import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/choices.dart' as rust;
import 'src/rust/api/choices.dart' show Noted;
import 'src/rust/api/rows.dart';

/// Opens the user's own name for a channel or a conversation.
void openOwnName(BuildContext context, ChannelRow channel) =>
    Navigator.push(context, MaterialPageRoute<void>(builder: (_) => OwnNameScreen(channel)));

/// The name only the user sees. Saved empty, the real one is back.
class const OwnNameScreen(final ChannelRow channel, {super.key}) extends StatefulWidget {
  @override
  State<OwnNameScreen> createState() => _OwnNameScreenState();
}

class _OwnNameScreenState extends State<OwnNameScreen> with ForAccount {
  static final _longest = rust.longestOwnName();
  late final _name = TextEditingController(
    text: widget.channel.name == widget.channel.realName ? null : widget.channel.name,
  );

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  bool get _tooLong => _name.text.trim().characters.length > _longest;

  void _save() {
    if (_tooLong || !mayGo('Name it again.')) return;
    rust.nameChannel(account: account, channelId: widget.channel.id, name: _name.text);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _name,
    builder: (context, _) => Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Rename for me'),
        bottom: const BarLine(),
        actions: [BarButton('Save', onPressed: _tooLong ? null : _save)],
      ),
      body: ListView(
        padding: pagePadding(context),
        children: [
          LabeledField(
            label: 'Your name for it',
            controller: _name,
            hint: widget.channel.realName,
            autofocus: true,
            sentences: true,
            action: .done,
            problem: _tooLong ? 'Use at most $_longest characters.' : null,
            note: 'Only you see it, on all your devices. Leave it empty to use the real name.',
            onSubmitted: _save,
          ),
        ],
      ),
    ),
  );
}

/// Opens the user's private note on something.
void openNote(BuildContext context, Noted what, String id, {required String hint}) =>
    Navigator.push(
      context,
      MaterialPageRoute<void>(builder: (_) => NoteScreen(what, id, hint: hint)),
    );

/// The user's private note on something. Saved empty, it is gone.
class const NoteScreen(final Noted what, final String id, {super.key, required final String hint})
    extends StatefulWidget {
  @override
  State<NoteScreen> createState() => _NoteScreenState();
}

class _NoteScreenState extends State<NoteScreen> with ForAccount {
  static final _longest = rust.longestNote();
  late final _note = TextEditingController(
    text: rust.noteOn(what: widget.what, id: widget.id),
  );

  @override
  void dispose() {
    _note.dispose();
    super.dispose();
  }

  bool get _tooLong => _note.text.trim().characters.length > _longest;

  void _save() {
    if (_tooLong || !mayGo('Write it again.')) return;
    rust.setNote(account: account, what: widget.what, id: widget.id, note: _note.text);
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _note,
    builder: (context, _) => Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Private note'),
        bottom: const BarLine(),
        actions: [BarButton('Save', onPressed: _tooLong ? null : _save)],
      ),
      body: ListView(
        padding: pagePadding(context),
        children: [
          LabeledField(
            label: 'Note',
            controller: _note,
            hint: widget.hint,
            autofocus: true,
            sentences: true,
            action: .done,
            problem: _tooLong ? 'Use at most $_longest characters.' : null,
            note: 'Only you can see it, on all your devices.',
            onSubmitted: _save,
          ),
        ],
      ),
    ),
  );
}
