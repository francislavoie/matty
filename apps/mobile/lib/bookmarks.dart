import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'emoji.dart';
import 'files.dart';
import 'form.dart';
import 'links.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Opens what a bookmark leads to.
Future<void> _open(BuildContext context, Bookmark bookmark) async {
  if (bookmark.file case final file?) return openFile(context, file.id, file.name);
  if (bookmark.link case final link?) {
    await followLink(context, link, disguise: bookmark.disguise);
  }
}

/// What can be done with a bookmark, which for a guest and a file is nothing.
VoidCallback? _menu(BuildContext screen, String channelId, Bookmark bookmark) {
  final rights = Core.read(screen).about[channelId]?.bookmarks;
  Future<void> delete() async {
    final sure = await confirm(
      screen,
      title: 'Delete “${bookmark.name}”?',
      text: 'It leaves the channel for everyone in it.',
      action: 'Delete',
    );
    if (sure) unawaited(rust.deleteBookmark(channelId: channelId, bookmarkId: bookmark.id));
  }

  final actions = [
    if (bookmark.link case final link?)
      (
        LucideIcons.link,
        'Copy link',
        () {
          Clipboard.setData(ClipboardData(text: link));
          ScaffoldMessenger.of(screen).showSnackBar(const SnackBar(content: Text('Link copied')));
        },
      ),
    if (rights?.canEdit ?? false)
      (
        LucideIcons.pencil,
        'Edit bookmark',
        () => Navigator.push(
          screen,
          MaterialPageRoute<void>(builder: (_) => BookmarkScreen(channelId, bookmark: bookmark)),
        ),
      ),
  ];
  final last = (rights?.canDelete ?? false) ? ('Delete bookmark', delete) : null;
  if (actions.isEmpty && last == null) return null;
  return () => showActions(screen, bookmark.name, actions, last: last);
}

/// What stands before a bookmark's name. It turns while its file comes.
class const _BookmarkIcon(final Bookmark bookmark, {required final double size})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final Bookmark(:emoji, :emojiName, :file) = bookmark;
    return SizedBox.square(
      dimension: size,
      child: core.downloads[file?.id] is Transfer_Moving
          ? const CircularProgressIndicator(strokeWidth: 2, semanticsLabel: 'Downloading')
          : emoji.isNotEmpty || core.customEmoji.containsKey(emojiName)
          ? FittedBox(
              child: ExcludeSemantics(
                child: EmojiGlyph(name: emojiName, emoji: emoji, size: size),
              ),
            )
          : Icon(
              file == null ? LucideIcons.link : fileIcon(file.name),
              size: size,
              color: ColorScheme.of(context).onSurfaceVariant,
            ),
    );
  }
}

/// A channel's bookmarks next to each other, under its title.
class const BookmarksBar(final String channelId, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final rows = Core.of(context).about[channelId]?.bookmarks.rows ?? const [];
    return Container(
      width: .infinity,
      decoration: BoxDecoration(border: Border(bottom: Divider.createBorderSide(context))),
      child: SingleChildScrollView(
        scrollDirection: .horizontal,
        padding: const .symmetric(horizontal: 8),
        child: Row(
          children: [
            for (final bookmark in rows)
              Semantics(
                key: ValueKey(bookmark.id),
                container: true,
                button: true,
                label: '${bookmark.name}, ${bookmark.file == null ? 'link' : 'file'}',
                child: InkWell(
                  onTap: () => _open(context, bookmark),
                  onLongPress: _menu(context, channelId, bookmark),
                  child: Container(
                    constraints: const BoxConstraints(minHeight: 44, minWidth: 44, maxWidth: 216),
                    padding: const .symmetric(horizontal: 8),
                    child: Row(
                      mainAxisSize: .min,
                      spacing: 8,
                      children: [
                        _BookmarkIcon(bookmark, size: 16),
                        Flexible(
                          child: ExcludeSemantics(
                            child: Text(
                              bookmark.name,
                              maxLines: 1,
                              overflow: .ellipsis,
                              style: TextTheme.of(context).labelLarge,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

/// All of a channel's bookmarks, to add to and put in order.
class const BookmarksScreen(final String channelId, {super.key}) extends StatefulWidget {
  @override
  State<BookmarksScreen> createState() => _BookmarksScreenState();
}

class _BookmarksScreenState extends State<BookmarksScreen> with ForAccount {
  Bookmarks? _bookmarks;

  /// They stay where they were dropped until the core says so too.
  List<Bookmark> _rows = const [];

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final now = Core.of(context).about[widget.channelId]?.bookmarks;
    if (now == _bookmarks) return;
    _bookmarks = now;
    _rows = [...?now?.rows];
  }

  void _move(int from, int to) {
    final moved = _rows[from];
    setState(() {
      _rows
        ..removeAt(from)
        ..insert(to, moved);
    });
    rust.moveBookmark(channelId: widget.channelId, bookmarkId: moved.id, index: to);
  }

  Future<void> _add() async {
    final isFile = await pickOne(
      context,
      title: 'Add a bookmark',
      choices: const [(false, 'A link'), (true, 'A file')],
    );
    if (isFile == null || !mounted) return;
    final file = isFile ? await pickFile(context) : null;
    if (isFile && file == null) return;
    if (!mayGo('Add it again.') || !mounted) return;
    await Navigator.push(
      context,
      MaterialPageRoute<void>(builder: (_) => BookmarkScreen(widget.channelId, file: file)),
    );
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Bookmarks'),
      bottom: const BarLine(),
      actions: [if (_bookmarks?.canAdd ?? false) BarButton('Add', onPressed: _add)],
    ),
    body: _rows.isEmpty
        ? const EmptyNote('Links and files kept at the top of this channel will be listed here.')
        : ReorderableListView.builder(
            buildDefaultDragHandles: false,
            padding: .only(bottom: MediaQuery.paddingOf(context).bottom),
            itemCount: _rows.length,
            onReorderItem: _move,
            itemBuilder: (context, index) => _tile(context, index),
          ),
  );

  Widget _tile(BuildContext context, int index) {
    final bookmark = _rows[index];
    final quiet = ColorScheme.of(context).onSurfaceVariant;
    final menu = _menu(context, widget.channelId, bookmark);
    return ListTile(
      key: ValueKey(bookmark.id),
      minTileHeight: 60,
      contentPadding: const .only(left: 16, right: 4),
      leading: _BookmarkIcon(bookmark, size: 20),
      title: Text(
        bookmark.name,
        maxLines: 2,
        overflow: .ellipsis,
        style: TextTheme.of(context).bodyLarge,
      ),
      subtitle: switch (bookmark.file?.name ?? bookmark.link) {
        final about? when about != bookmark.name => Text(about, maxLines: 1, overflow: .ellipsis),
        _ => null,
      },
      trailing: Row(
        mainAxisSize: .min,
        children: [
          if (menu != null)
            IconButton(
              tooltip: 'More for ${bookmark.name}',
              onPressed: menu,
              icon: Icon(LucideIcons.ellipsis, size: 20, color: quiet),
            ),
          if (_rows.length > 1 && (_bookmarks?.canMove ?? false))
            ReorderableDragStartListener(
              index: index,
              child: SizedBox.square(
                dimension: 44,
                child: Icon(LucideIcons.gripVertical, size: 20, color: quiet),
              ),
            ),
        ],
      ),
      onTap: () => _open(context, bookmark),
    );
  }
}

/// Adds a link or [file] to a channel's bookmarks, or changes [bookmark].
class const BookmarkScreen(
  final String channelId, {
  super.key,
  final Bookmark? bookmark,
  final PickedFile? file,
}) extends StatefulWidget {
  @override
  State<BookmarkScreen> createState() => _BookmarkScreenState();
}

class _BookmarkScreenState extends State<BookmarkScreen> with ForAccount {
  late final _link = TextEditingController(text: widget.bookmark?.link);
  late final _name = TextEditingController(text: widget.bookmark?.name ?? widget.file?.name);

  /// The emoji's name, and what shows it.
  late (String, String) _emoji = switch (widget.bookmark) {
    Bookmark(:final emojiName, :final emoji) => (emojiName, emoji),
    null => ('', ''),
  };
  BookmarkProblem? _problem;

  bool get _isFile => widget.file != null || widget.bookmark?.file != null;

  @override
  void dispose() {
    _link.dispose();
    _name.dispose();
    super.dispose();
  }

  Future<void> _save() async {
    if (!mayGo('Add it again.')) return;
    final problem = rust.bookmarkProblem(name: _name.text, link: _isFile ? null : _link.text);
    if (problem != null) return setState(() => _problem = problem);
    if (widget.file case final file?) {
      final core = Core.read(context);
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text('Adding ${file.name}…')));
      Navigator.pop(context);
      final read = await rust.addBookmarkFile(
        account: account,
        channelId: widget.channelId,
        path: file.path,
        fileName: file.name,
        name: _name.text,
        emoji: _emoji.$1,
      );
      if (!read && core.account == account) {
        core.failures.add('Your phone could not read this file.');
      }
      return;
    }
    rust.saveBookmark(
      account: account,
      channelId: widget.channelId,
      bookmarkId: widget.bookmark?.id,
      name: _name.text,
      link: _isFile ? '' : _link.text,
      emoji: _emoji.$1,
    );
    Navigator.pop(context);
  }

  Future<void> _pickEmoji() async {
    FocusManager.instance.primaryFocus?.unfocus();
    final choice = await pickEmoji(context);
    if (choice != null && mounted) setState(() => _emoji = (choice.name, choice.emoji));
  }

  @override
  Widget build(BuildContext context) {
    final (emojiName, emoji) = _emoji;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.bookmark == null ? 'Add bookmark' : 'Edit bookmark'),
        bottom: const BarLine(),
        actions: [BarButton(widget.bookmark == null ? 'Add' : 'Save', onPressed: _save)],
      ),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: const .all(16),
        children: [
          if (!_isFile) ...[
            LabeledField(
              label: 'Link',
              controller: _link,
              hint: 'https://example.com',
              problem: _problem == .link ? 'Enter a web address, such as example.com.' : null,
              keyboard: .url,
              action: .next,
              autofocus: widget.bookmark == null,
            ),
            const SizedBox(height: 16),
          ],
          LabeledField(
            label: _isFile ? 'Name' : 'Name (optional)',
            controller: _name,
            problem: switch (_problem) {
              .noName => 'Enter a name.',
              .longName => 'At most 64 characters.',
              _ => null,
            },
            note: _isFile
                ? 'Shown instead of the file’s name.'
                : 'Leave it empty to use the link’s address.',
            action: .done,
          ),
          const SizedBox(height: 16),
          Labeled(
            label: 'Emoji (optional)',
            note: 'Shown instead of the ${_isFile ? 'file' : 'link'}’s icon.',
            child: ChoiceBox(
              emoji.isEmpty && emojiName.isNotEmpty ? ':$emojiName:' : emoji,
              hint: 'Choose',
              icon: LucideIcons.smile,
              onTap: _pickEmoji,
              onClear: () => setState(() => _emoji = ('', '')),
            ),
          ),
          const SizedBox(height: 16),
          const Note('Everyone in the channel sees it at the top.'),
        ],
      ),
    );
  }
}
