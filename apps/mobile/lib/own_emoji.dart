import 'dart:typed_data';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'emoji.dart';
import 'files.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/own_emoji.dart' as rust;
import 'src/rust/api/rows.dart';

/// The server's own emoji, which everyone on it can use.
class const OwnEmojiScreen({super.key}) extends StatefulWidget {
  @override
  State<OwnEmojiScreen> createState() => _OwnEmojiScreenState();
}

class _OwnEmojiScreenState extends State<OwnEmojiScreen> with ForAccount {
  String _filter = '';

  Future<void> _delete(OwnEmoji emoji) async {
    final sure = await confirm(
      context,
      title: 'Delete :${emoji.name}:?',
      text: 'Nobody on this server can use it any more, and messages show its name instead.',
      action: 'Delete',
    );
    if (sure && mounted && mayGo('Delete it again.')) {
      await rust.deleteEmoji(account: account, id: emoji.id);
    }
  }

  @override
  Widget build(BuildContext context) {
    // It says when they change.
    Core.of(context);
    final all = rust.ownEmoji();
    final found = all.where((emoji) => emoji.name.contains(_filter)).toList();
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Custom emoji'),
        bottom: const BarLine(),
        actions: [
          BarButton(
            'Add',
            onPressed: () => Navigator.push(
              context,
              MaterialPageRoute<void>(builder: (_) => const NewEmojiScreen()),
            ),
          ),
        ],
      ),
      body: all.isEmpty
          ? const EmptyNote('Add a picture that everyone on this server can use as an emoji.')
          : Column(
              children: [
                const SizedBox(height: 8),
                SearchBox(
                  'Search custom emoji',
                  onChanged: (text) => setState(() => _filter = text.trim().toLowerCase()),
                ),
                Expanded(
                  child: found.isEmpty
                      ? const EmptyNote('No emoji has that name.')
                      : ListView.builder(
                          keyboardDismissBehavior: .onDrag,
                          padding: .only(bottom: 16 + MediaQuery.paddingOf(context).bottom),
                          itemCount: found.length,
                          itemBuilder: (context, index) {
                            final emoji = found[index];
                            return ListTile(
                              key: ValueKey(emoji.id),
                              contentPadding: const .only(left: 16, right: 4),
                              leading: SizedBox.square(
                                dimension: 28,
                                child: Core.of(context).customEmoji.containsKey(emoji.name)
                                    ? EmojiGlyph(name: emoji.name, emoji: '', size: 28)
                                    : null,
                              ),
                              title: Text(':${emoji.name}:', maxLines: 1, overflow: .ellipsis),
                              trailing: emoji.canDelete
                                  ? IconButton(
                                      tooltip: 'Delete :${emoji.name}:',
                                      onPressed: () => _delete(emoji),
                                      icon: const Icon(LucideIcons.trash2, size: 20),
                                    )
                                  : null,
                            );
                          },
                        ),
                ),
              ],
            ),
    );
  }
}

/// Adds an emoji to the server.
class const NewEmojiScreen({super.key}) extends StatefulWidget {
  @override
  State<NewEmojiScreen> createState() => _NewEmojiScreenState();
}

class _NewEmojiScreenState extends State<NewEmojiScreen> with ForAccount {
  final _name = TextEditingController();
  ({Uint8List bytes, String name})? _picture;
  String? _pictureProblem;
  bool _busy = false;

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  Future<void> _choose() async {
    // Emoji are small, and the server takes no more than 512 KB.
    final picked = await pickPicture(context, title: 'Emoji picture', most: 256);
    if (picked == null || !mounted) return;
    setState(() {
      _pictureProblem = rust.emojiPictureProblem(bytes: picked.bytes);
      _picture = _pictureProblem == null ? picked : null;
    });
  }

  Future<void> _add() async {
    final picture = _picture;
    final name = _name.text.trim();
    if (_busy || picture == null || !mayGo('Add it again.')) return;
    final core = Core.read(context);
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    setState(() => _busy = true);
    await rust.addEmoji(account: account, name: name, bytes: picture.bytes, file: picture.name);
    bool there() => rust.ownEmoji().any((emoji) => emoji.name == name);
    await core.refused(() => !mounted || there(), const Duration(seconds: 30));
    if (!mounted) return;
    if (there()) return Navigator.pop(context);
    setState(() => _busy = false);
  }

  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return ListenableBuilder(
      listenable: _name,
      builder: (context, _) {
        final name = _name.text.trim();
        // Once it is there, its name is taken: by itself.
        final problem = _busy ? null : rust.emojiNameProblem(name: name);
        return Screen(
          appBar: AppBar(
            titleSpacing: 0,
            title: const Text('Add emoji'),
            bottom: const BarLine(),
            actions: [
              BarButton(
                'Add',
                onPressed: _busy || _picture == null || name.isEmpty || problem != null
                    ? null
                    : _add,
              ),
            ],
          ),
          body: ListView(
            keyboardDismissBehavior: .onDrag,
            padding: const .all(16),
            children: [
              Row(
                spacing: 12,
                children: [
                  Container(
                    width: 56,
                    height: 56,
                    padding: const .all(8),
                    decoration: ShapeDecoration(
                      color: colors.surfaceContainer,
                      shape: const RoundedSuperellipseBorder(borderRadius: .all(.circular(10))),
                    ),
                    child: switch (_picture) {
                      final picture? => Image.memory(picture.bytes, semanticLabel: 'Your picture'),
                      null => Icon(LucideIcons.smile, color: colors.onSurfaceVariant),
                    },
                  ),
                  TextButton(
                    onPressed: _busy ? null : _choose,
                    child: Text(_picture == null ? 'Choose picture' : 'Choose another'),
                  ),
                ],
              ),
              const SizedBox(height: 8),
              if (_pictureProblem case final problem?)
                Problem(problem)
              else
                const Note('PNG, JPEG or GIF, up to 512 KB.'),
              const SizedBox(height: 16),
              LabeledField(
                label: 'Name',
                controller: _name,
                hint: 'party-parrot',
                action: .done,
                autofocus: true,
                problem: problem,
                note:
                    'Others use it as :${name.isEmpty ? 'name' : name}: in messages and reactions.',
              ),
            ],
          ),
        );
      },
    );
  }
}
