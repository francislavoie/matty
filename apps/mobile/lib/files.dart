import 'dart:convert';
import 'dart:io';

import 'package:file_selector/file_selector.dart' hide openFile;
import 'package:file_selector/file_selector.dart' as selector show openFile;
import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:flutter/services.dart';
import 'package:image_picker/image_picker.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart' hide Card;
import 'package:share_plus/share_plus.dart';
import 'package:url_launcher/url_launcher.dart';

import 'accounts.dart';
import 'conversation.dart';
import 'core.dart';
import 'dates.dart';
import 'form.dart';
import 'integrations.dart';
import 'links.dart';
import 'message.dart';
import 'parts.dart';
import 'pdf.dart';
import 'priority.dart';
import 'text_file.dart';
import 'gifs.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/attachments.dart';
import 'src/rust/api/burn.dart' show burnsAfter;
import 'src/rust/api/rows.dart';
import 'theme.dart';

/// What can go with a message.
enum const Extra(final String label, final IconData icon) {
  photos('Photos and videos', LucideIcons.image),
  camera('Take a photo', LucideIcons.camera),
  video('Take a video', LucideIcons.video),
  files('Files', LucideIcons.paperclip),
  gif('GIF', LucideIcons.film),
  priority('Priority', LucideIcons.circleAlert),
  burn('Burn-on-read', LucideIcons.flame),
  replies('Saved replies', LucideIcons.messageSquareQuote),
}

/// A file on the phone.
typedef PickedFile = ({String path, String name});

/// One that is to go with a message: how many bytes it has, and whether the
/// phone knows what it is called.
typedef NewAttachment = ({String path, String name, int size, bool named});

/// Asks what to add to the message being written: files from somewhere, or in a
/// channel its priority or that it is deleted once it is read, where the
/// server has that. [onWords] adds to its text:
/// what a GIF or one of the user's saved replies says. With [extra] it does not
/// ask.
Future<void> attachFiles(
  BuildContext context,
  String channelId,
  String rootId, {
  Extra? extra,
  required Future<void> Function(Future<String?> Function() pick) onWords,
  required Future<String?> Function() replies,
}) async {
  final core = Core.read(context);
  final workspace = core.workspace;
  final source =
      extra ??
      await _ask(context, [
        if (core.me?.takesFiles ?? true) ..._files,
        if (core.me?.hasGifs ?? false) .gif,
        if (rootId.isEmpty && (core.me?.canPrioritize ?? false)) .priority,
        if (rootId.isEmpty && burnsAfter(channelId: channelId) != null) .burn,
        .replies,
      ]);
  if (source == null) return;
  if (source == .replies || source == .gif) {
    if (context.mounted) await onWords(source == .gif ? () => pickGif(context) : replies);
    return;
  }
  if (source == .burn) return core.burn(channelId, true);
  final picked = source == .priority
      ? null
      : await Unpicked.during(core, channelId, rootId, () => _pick(core, source, many: true));
  if (picked != null && picked.isEmpty) return;
  // It is for the server it was picked for.
  if (core.workspace != workspace) return core.moved('Attach it again.');
  if (!context.mounted) return;
  if (picked == null) return choosePriority(context, channelId);
  if (!context.mounted) return;
  final note = addFiles(core, channelId, rootId, [
    for (final (file, :named) in picked)
      (path: file.path, name: file.name, size: _bytes(file.path), named: named),
  ]);
  if (note != null) core.failures.add(note);
}

/// Android may close Matty while its camera or photos are open, and hands over
/// what was picked when Matty starts again. This remembers for what message.
abstract final class Unpicked {
  static Future<File> get _note async => File('${(await appFolders()).$2.path}/picking');

  static Future<T> during<T>(
    MattyCore core,
    String channelId,
    String rootId,
    Future<T> Function() pick,
  ) async {
    if (!_isAndroid) return pick();
    final note = await _note;
    try {
      await note.writeAsString(jsonEncode([core.accounts.open, channelId, rootId]));
    } on FileSystemException {
      // Without room on the phone, only this is lost.
    }
    try {
      return await pick();
    } finally {
      if (note.existsSync()) note.deleteSync();
    }
  }

  /// Puts what was picked with the message, once its account is open.
  static Future<void> takeBack(MattyCore core) async {
    if (!_isAndroid) return;
    final note = await _note;
    if (!note.existsSync()) return;
    final [account, channelId, rootId] = [
      ...(jsonDecode(note.readAsStringSync()) as List<Object?>).cast<String?>(),
    ];
    note.deleteSync();
    final LostDataResponse(:files) = await ImagePicker().retrieveLostData();
    if (files == null || files.isEmpty) return;
    await core.until(() => core.loaded, const Duration(seconds: 30));
    if (!core.loaded || core.accounts.open != account) return;
    // Files of a draft stay with it only once they were asked for.
    core.attached(channelId!, rootId!);
    final problem = addFiles(core, channelId, rootId, [
      for (final file in files)
        (path: file.path, name: file.name, size: _bytes(file.path), named: isNamed(file.name)),
    ]);
    core.failures.add(problem ?? 'What you picked is with the message you were writing.');
  }
}

/// Adds as many of [files] to the message being written as the server takes,
/// and says why the others are left out.
String? addFiles(MattyCore core, String channelId, String rootId, List<NewAttachment> files) {
  final names = [for (final file in core.attached(channelId, rootId)) file.name];
  final held = names.length;
  for (final file in files) {
    names.add(file.named ? file.name : _nameFor(file.name, names));
  }
  final added = names.sublist(held);
  final Admitted(:taken, :note) = admitFiles(
    files: [
      for (final (index, name) in added.indexed) NewFile(name: name, size: files[index].size),
    ],
    held: held,
  );
  for (final (index, name) in added.indexed) {
    if (taken[index]) core.attach(channelId, rootId, path: files[index].path, name: name);
  }
  return note;
}

/// Adds a picture that was pasted.
void addPasted(MattyCore core, String channelId, String rootId, String path) {
  final note = addFiles(core, channelId, rootId, [
    (path: path, name: path.split('/').last, size: _bytes(path), named: false),
  ]);
  if (note != null) core.failures.add(note);
}

/// Whether a photo's name is one it was given, not one a phone made up.
bool isNamed(String name) => !_nameless.hasMatch(name);

/// How large a file is. One that cannot be read says so when it is sent.
int _bytes(String path) {
  try {
    return File(path).lengthSync();
  } on FileSystemException {
    return 0;
  }
}

/// Asks for one file, and where from.
Future<PickedFile?> pickFile(BuildContext context) async {
  final core = Core.read(context);
  final source = await _ask(context, _files);
  if (source == null) return null;
  final picked = await _pick(core, source, many: false);
  if (picked.isEmpty) return null;
  final (file, :named) = picked.first;
  return (path: file.path, name: named ? file.name : _nameFor(file.name, const []));
}

const _files = <Extra>[.photos, .camera, .video, .files];

Future<Extra?> _ask(BuildContext context, List<Extra> extras) => openSheet(
  context,
  (context) => SheetRows([
    for (final extra in extras)
      SheetAction(extra.icon, extra.label, onTap: () => Navigator.pop(context, extra)),
  ]),
);

/// What the user picks, and whether the phone knows its name.
Future<List<(XFile, {bool named})>> _pick(
  MattyCore core,
  Extra source, {
  required bool many,
}) async {
  // Phones have to be told that any file will do.
  const any = [
    XTypeGroup(uniformTypeIdentifiers: ['public.item'], mimeTypes: ['*/*']),
  ];
  try {
    final files = switch (source) {
      .photos when many => await ImagePicker().pickMultipleMedia(requestFullMetadata: false),
      .photos => [?await ImagePicker().pickMedia(requestFullMetadata: false)],
      .camera => [?await ImagePicker().pickImage(source: .camera, requestFullMetadata: false)],
      .video => [?await ImagePicker().pickVideo(source: .camera)],
      .files when many => await openFiles(acceptedTypeGroups: any),
      .files => [?await selector.openFile(acceptedTypeGroups: any)],
      .gif || .priority || .burn || .replies => const <XFile>[],
    };
    return [for (final file in files) (file, named: source == .files || isNamed(file.name))];
  } on PlatformException catch (error) {
    core.failures.add(cannotPick(error));
    return const [];
  }
}

/// Why the phone's camera or photos did not open.
String cannotPick(PlatformException error) => error.code == 'camera_access_denied'
    ? 'Matty may not use the camera. You can change that in your phone’s settings.'
    : 'Your phone could not open that.';

enum _Picture { photos, camera, none }

/// Asks for a new picture of someone or something. Its bytes are empty to
/// remove the one there is, which is offered when it is [removable].
Future<({Uint8List bytes, String name})?> pickPicture(
  BuildContext context, {
  required String title,
  String remove = '',
  bool removable = false,
  CameraDevice camera = .rear,
  double most = 1024,
}) async {
  final core = Core.read(context);
  final choice = await pickOne(
    context,
    title: title,
    choices: [
      (_Picture.photos, 'Choose a photo'),
      (_Picture.camera, 'Take a photo'),
      if (removable) (_Picture.none, remove),
    ],
  );
  if (choice == null) return null;
  if (choice == .none) return (bytes: Uint8List(0), name: '');
  try {
    final photo = await ImagePicker().pickImage(
      source: choice == .camera ? .camera : .gallery,
      preferredCameraDevice: camera,
      // Makes an iPhone's photo one the server takes, and small.
      maxWidth: most,
      maxHeight: most,
      imageQuality: 90,
      requestFullMetadata: false,
    );
    return photo == null ? null : (bytes: await photo.readAsBytes(), name: photo.name);
  } on PlatformException catch (error) {
    core.failures.add(cannotPick(error));
    return null;
  }
}

/// What phones call a photo that has no name.
final _nameless = RegExp(r'^(image_picker.*|\d+|[\da-f-]{36})\.\w+$');

/// `Photo.jpg`, or `Photo 2.jpg` beside another.
String _nameFor(String name, List<String> others) {
  final kind = name.split('.').last.toLowerCase();
  final what = const ['mov', 'mp4', 'm4v'].contains(kind) ? 'Video' : 'Photo';
  final taken = others.where((other) => other.startsWith(what)).length;
  return taken == 0 ? '$what.$kind' : '$what ${taken + 1}.$kind';
}

/// Whether the server lets phones have files. Says so when it does not.
bool _mayFetch(MattyCore core) {
  final account = core.accounts.current;
  if (account?.rules?.downloads ?? true) return true;
  core.failures.add('${account!.name} does not let phones download files.');
  return false;
}

/// Fetches a file and gives its place on the phone, unless the server does not
/// let phones have files.
Future<String?> fetchFile(BuildContext context, String id, String name) async {
  final core = Core.read(context);
  return _mayFetch(core) ? core.download(id, name) : null;
}

/// Opens a file after fetching it: text here, and anything else in the phone's
/// own viewer, unless the server keeps files inside the app.
Future<void> openFile(BuildContext context, String id, String name) async {
  final core = Core.read(context);
  final account = core.accounts.current;
  if (!_mayFetch(core)) return;
  final inside = account?.rules?.viewOnly ?? false;
  void refuse() => core.failures.add(
    'Matty cannot show this kind of file, and ${account!.name} keeps files inside the app.',
  );
  final isPdf = name.toLowerCase().endsWith('.pdf');
  if (inside && !isPdf && !isTextFile(name: name)) return refuse();
  final path = await core.download(id, name);
  // Whoever left the screen while it came does not want it anymore.
  if (path == null || !context.mounted) return;
  final text = await readTextFile(path: path, name: name);
  if (!context.mounted) return;
  if (text != null) {
    await Navigator.push(
      context,
      MaterialPageRoute<void>(
        builder: (_) => TextFileScreen(text, name: name, buttons: FileButtons(id, name)),
      ),
    );
    return;
  }
  if (inside) {
    final pages = isPdf ? await pdfPages(path) : null;
    if (pages == null) return refuse();
    if (!context.mounted) return;
    await Navigator.push(
      context,
      MaterialPageRoute<void>(
        builder: (_) => PdfScreen(path, name: name, pages: pages),
      ),
    );
    return;
  }
  if (!await openElsewhere(path)) core.failures.add('Your phone has no app that opens this file.');
}

/// Brings up the phone's share sheet for a file, which can also save it.
Future<void> _share(BuildContext context, String id, String name) async {
  final path = await Core.read(context).download(id, name);
  if (path == null || !context.mounted) return;
  // An iPad points the sheet at what was tapped.
  final button = context.findRenderObject()! as RenderBox;
  await SharePlus.instance.share(
    ShareParams(
      files: [XFile(path)],
      sharePositionOrigin: button.localToGlobal(.zero) & button.size,
    ),
  );
}

/// Puts a file in an Android phone's Downloads, or on an older one where the
/// user says. An iPhone does that from its share sheet.
Future<void> _saveToPhone(BuildContext context, String id, String name) async {
  final core = Core.read(context);
  final messenger = ScaffoldMessenger.of(context);
  final path = await core.download(id, name);
  if (path == null) return;
  switch (await saveOnPhone(path)) {
    case 'saved':
      messenger
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text('$name is saved on your phone.')));
    case 'failed':
      core.failures.add('Your phone could not save $name.');
  }
}

final bool _isAndroid = defaultTargetPlatform == .android;

/// What can be done with a file besides opening it.
List<(IconData, String, VoidCallback)> _fileActions(BuildContext screen, String id, String name) {
  final core = Core.read(screen);
  return [
    if (core.sharesFiles && _isAndroid) ...[
      (LucideIcons.download, 'Save to phone', () => _saveToPhone(screen, id, name)),
      (LucideIcons.share2, 'Share', () => _share(screen, id, name)),
    ] else if (core.sharesFiles)
      (LucideIcons.share, 'Share or save', () => _share(screen, id, name)),
    if (core.linksFiles) (LucideIcons.link, 'Copy public link', () => _copyPublicLink(screen, id)),
  ];
}

/// Saves and shares what a screen shows, at the end of its bar. Empty where files
/// may not leave the app.
class const FileButtons(final String id, final String name, {super.key, final Color? color})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    if (!core.sharesFiles) return const SizedBox.shrink();
    final moving = core.downloads[id] is Transfer_Moving;
    Widget button(String label, IconData icon, Future<void> Function(BuildContext) act) => Builder(
      builder: (context) => IconButton(
        tooltip: label,
        color: color,
        onPressed: moving ? null : () => act(context),
        icon: Icon(icon),
      ),
    );
    return Row(
      mainAxisSize: .min,
      children: [
        if (moving)
          const SizedBox.square(
            dimension: 44,
            child: Center(child: _Progress(0, label: 'Downloading')),
          ),
        if (_isAndroid) ...[
          if (!moving)
            button('Save to phone', LucideIcons.download, (at) => _saveToPhone(at, id, name)),
          button('Share', LucideIcons.share2, (at) => _share(at, id, name)),
        ] else if (!moving)
          button('Share or save', LucideIcons.share, (at) => _share(at, id, name)),
      ],
    );
  }
}

/// Copies a link to a file that works without signing in.
Future<void> _copyPublicLink(BuildContext context, String id) async {
  final core = Core.read(context);
  final messenger = ScaffoldMessenger.of(context);
  final made = await core.answer(
    core.publicLinks.stream.where((made) => made.fileId == id),
    () => rust.makePublicLink(fileId: id),
  );
  if (made == null) return;
  await Clipboard.setData(ClipboardData(text: made.link));
  messenger
    ..hideCurrentSnackBar()
    ..showSnackBar(
      const SnackBar(content: Text('Link copied. Anyone who has it can open the file.')),
    );
}

/// `2.4 MB`.
String fileSize(int bytes) => switch (bytes) {
  < 1000 => '$bytes bytes',
  < 1000 * 1000 => '${(bytes / 1000).round()} KB',
  < 1000 * 1000 * 1000 => '${(bytes / (1000 * 1000)).toStringAsFixed(1)} MB',
  _ => '${(bytes / (1000 * 1000 * 1000)).toStringAsFixed(1)} GB',
};

/// What stands for a file of that name.
IconData fileIcon(String name) => switch (name.split('.').last.toLowerCase()) {
  'jpg' || 'jpeg' || 'png' || 'gif' || 'webp' || 'heic' || 'svg' => LucideIcons.fileImage,
  'mp4' || 'mov' || 'webm' || 'mkv' => LucideIcons.fileVideoCamera,
  'mp3' || 'm4a' || 'wav' || 'ogg' || 'flac' => LucideIcons.fileHeadphone,
  'csv' || 'xls' || 'xlsx' || 'numbers' => LucideIcons.fileSpreadsheet,
  'zip' || 'gz' || 'tar' || '7z' || 'rar' => LucideIcons.fileArchive,
  _ => LucideIcons.fileText,
};

const _box = RoundedSuperellipseBorder(borderRadius: .all(.circular(10)));

/// Turns while there is nothing to measure yet.
class const _Progress(final double value, {final String? label}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: 20,
    child: CircularProgressIndicator(
      value: value > 0 ? value : null,
      strokeWidth: 2.5,
      semanticsLabel: label,
    ),
  );
}

/// The files that go with the message being written.
class const AttachedFiles(
  final List<Attachment> files, {
  super.key,
  final ValueChanged<Attachment>? onRetry,
  required final ValueChanged<Attachment> onDetach,
  final void Function(Attachment file, String name)? onRename,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Align(
    alignment: .centerStart,
    heightFactor: 1,
    child: SingleChildScrollView(
      scrollDirection: .horizontal,
      padding: const .fromLTRB(besideButton, 0, besideButton, 8),
      child: Row(
        crossAxisAlignment: .start,
        spacing: 8,
        children: [for (final file in files) _file(context, file)],
      ),
    ),
  );

  Widget _file(BuildContext context, Attachment file) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final failed = switch (file.state) {
      Transfer_Failed(:final reason) => reason,
      _ => null,
    };
    return Semantics(
      container: true,
      child: InkWell(
        customBorder: _box,
        onTap: switch (failed) {
          null when file.path.isEmpty || onRename == null => null,
          null => () async {
            final name = await Navigator.push(
              context,
              MaterialPageRoute<String>(
                fullscreenDialog: true,
                builder: (_) => _RenameScreen(file.name),
              ),
            );
            if (name != null) onRename!(file, name);
          },
          _ => () => onRetry?.call(file),
        },
        child: Ink(
          width: 240,
          decoration: ShapeDecoration(color: colors.surfaceContainer, shape: _box),
          child: Row(
            children: [
              Padding(
                padding: const .all(8),
                child: SizedBox.square(
                  dimension: 40,
                  child: file.isPicture
                      ? ClipRSuperellipse(
                          borderRadius: const .all(.circular(8)),
                          child: switch (file.image) {
                            null => Image.file(
                              File(file.path),
                              fit: .cover,
                              cacheWidth: 160,
                              excludeFromSemantics: true,
                              errorBuilder: (_, _, _) => const Icon(LucideIcons.fileImage),
                            ),
                            final image => switch (Core.of(context).image(image)) {
                              null => const Icon(LucideIcons.fileImage),
                              final bytes => Image.memory(
                                bytes,
                                fit: .cover,
                                cacheWidth: 160,
                                excludeFromSemantics: true,
                              ),
                            },
                          },
                        )
                      : Icon(fileIcon(file.name), color: colors.onSurfaceVariant),
                ),
              ),
              Expanded(
                child: Padding(
                  padding: const .symmetric(vertical: 8),
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(file.name, maxLines: 1, overflow: .ellipsis, style: text.labelLarge),
                      if (failed != null)
                        Text(
                          failed,
                          maxLines: 2,
                          overflow: .ellipsis,
                          style: text.bodySmall!.copyWith(color: colors.error),
                        ),
                    ],
                  ),
                ),
              ),
              if (file.state case Transfer_Moving(:final progress))
                Padding(
                  padding: const .only(left: 8),
                  child: _Progress(progress, label: 'Uploading'),
                )
              else if (failed != null)
                Padding(
                  padding: const .only(left: 8),
                  child: Icon(
                    LucideIcons.rotateCw,
                    size: 20,
                    color: colors.primary,
                    semanticLabel: 'Try again',
                  ),
                ),
              IconButton(
                tooltip: 'Remove ${file.name}',
                onPressed: () => onDetach(file),
                icon: Icon(LucideIcons.x, size: 20, color: colors.onSurfaceVariant),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Asks for another name for a file.
class const _RenameScreen(final String name) extends StatefulWidget {
  @override
  State<_RenameScreen> createState() => _RenameScreenState();
}

class _RenameScreenState extends State<_RenameScreen> {
  // Its ending stays, so it is not there to type over.
  late final _name = TextEditingController(text: _withoutEnding(widget.name));

  static String _withoutEnding(String name) => switch (name.lastIndexOf('.')) {
    <= 0 => name,
    final dot => name.substring(0, dot),
  };

  @override
  void initState() {
    super.initState();
    _name.selection = TextSelection(baseOffset: 0, extentOffset: _name.text.length);
  }

  @override
  void dispose() {
    _name.dispose();
    super.dispose();
  }

  void _save() => Navigator.pop(context, renamedFile(old: widget.name, typed: _name.text));

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: _name,
    builder: (context, value, _) {
      final fits = renamedFile(old: widget.name, typed: value.text) != null;
      return Screen(
        appBar: AppBar(
          titleSpacing: 0,
          title: const Text('Rename file'),
          bottom: const BarLine(),
          actions: [BarButton('Save', onPressed: fits ? _save : null)],
        ),
        body: ListView(
          padding: pagePadding(context),
          children: [
            LabeledField(
              label: 'Name',
              controller: _name,
              autofocus: true,
              action: .done,
              onSubmitted: fits ? _save : () => Navigator.pop(context),
            ),
          ],
        ),
      );
    },
  );
}

/// A file under a message. A tap opens it.
class const AttachedFile(final FileRow file, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      FileCard(file, icon: fileIcon(file.name), onTap: () => openFile(context, file.id, file.name));
}

/// How a file looks under a message.
class const FileCard(
  final FileRow file, {
  super.key,
  required final IconData icon,
  required final VoidCallback onTap,

  /// What a tap does, for a screen reader, when it does not open the file.
  final String? action,

  /// Shows between its name and what is said about it.
  final Widget? below,

  /// What is said in place of its size.
  final String? about,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final state = Core.watch(context, #download, (core) => core.downloads[file.id]);
    final leaves = Core.watch(context, #leaves, (core) => core.sharesFiles || core.linksFiles);
    return Padding(
      padding: const .only(top: 8, bottom: 4),
      child: Semantics(
        container: true,
        button: true,
        child: InkWell(
          customBorder: _box,
          onTap: onTap,
          child: Ink(
            decoration: ShapeDecoration(
              shape: _box.copyWith(side: BorderSide(color: colors.outlineVariant)),
            ),
            padding: const .all(12),
            child: Row(
              spacing: 12,
              children: [
                Icon(
                  icon,
                  color: action == null ? colors.onSurfaceVariant : colors.primary,
                  semanticLabel: action,
                ),
                Expanded(
                  child: Column(
                    crossAxisAlignment: .start,
                    children: [
                      Text(file.name, maxLines: 2, overflow: .ellipsis, style: text.labelLarge),
                      ?below,
                      if (about != null || file.size > 0)
                        Text(
                          about ?? fileSize(file.size),
                          style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                        ),
                    ],
                  ),
                ),
                // As high as the words beside it, and there whatever is in it:
                // the name does not wrap anew when a download starts.
                SizedBox(
                  width: 24,
                  height: 36,
                  child: switch (state) {
                    Transfer_Moving(:final progress) => Center(
                      child: _Progress(progress, label: 'Downloading'),
                    ),
                    _ when leaves => OverflowBox(
                      maxWidth: 44,
                      maxHeight: 44,
                      child: IconButton(
                        tooltip: 'More for ${file.name}',
                        onPressed: () => showActions(
                          lasting(context),
                          file.name,
                          _fileActions(lasting(context), file.id, file.name),
                        ),
                        icon: Icon(LucideIcons.ellipsis, size: 20, color: colors.onSurfaceVariant),
                      ),
                    ),
                    _ => null,
                  },
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// Files out of their messages. A tap opens one: a picture here, with the
/// others beside it, and anything else in the phone's own viewer.
class const FileList(
  final List<FoundFile> files, {
  super.key,

  /// Says which channel each is in.
  final bool withChannel = false,

  /// What else the list is narrowed by, before its own.
  final List<Widget> narrowed = const [],

  /// What it says without any files.
  final String none = 'No files match.',
}) extends StatefulWidget {
  @override
  State<FileList> createState() => _FileListState();
}

class _FileListState extends State<FileList> {
  /// What the list is narrowed to. Null for everything.
  FileKind? _kind;
  String? _author;

  static String _name(FileKind? kind) => switch (kind) {
    null => 'All file types',
    .document => 'Documents',
    .spreadsheet => 'Spreadsheets',
    .presentation => 'Presentations',
    .code => 'Code',
    .image => 'Images',
    .audio => 'Audio',
    .video => 'Video',
    .other => 'Other files',
  };

  static String _from(String? author) => author == null ? 'From anyone' : 'From $author';

  Future<void> _pickKind(Set<FileKind> kinds) async {
    final picked = await pickOne<(FileKind?,)>(
      context,
      title: 'File type',
      choices: [
        for (final kind in [null, ...FileKind.values.where(kinds.contains)]) ((kind,), _name(kind)),
      ],
      chosen: (_kind,),
    );
    if (picked != null && mounted) setState(() => _kind = picked.$1);
  }

  Future<void> _pickAuthor(Set<String> authors) async {
    final picked = await pickOne<(String?,)>(
      context,
      title: 'Sent by',
      choices: [
        ((null,), 'Anyone'),
        for (final author in authors.toList()..sort()) ((author,), author),
      ],
      chosen: (_author,),
    );
    if (picked != null && mounted) setState(() => _author = picked.$1);
  }

  void _open(List<FoundFile> files, FoundFile file) {
    if (file.image == null) {
      openFile(context, file.id, file.name);
      return;
    }
    final pictures = files.where((file) => file.image != null).toList();
    openImages(
      context,
      [for (final picture in pictures) picture.image!],
      first: pictures.indexOf(file),
      by: [for (final picture in pictures) picture.author],
    );
  }

  @override
  Widget build(BuildContext context) {
    final kinds = {for (final file in widget.files) file.kind};
    final authors = {
      for (final file in widget.files)
        if (file.author.isNotEmpty) file.author,
    };
    final shown = [
      for (final file in widget.files)
        if ((_kind == null || file.kind == _kind) && (_author == null || file.author == _author))
          file,
    ];
    return Column(
      crossAxisAlignment: .stretch,
      children: [
        NarrowBar([
          ...widget.narrowed,
          if (kinds.length > 1 || authors.length > 1 || _kind != null || _author != null) ...[
            Narrow(_name(_kind), onPressed: () => _pickKind(kinds)),
            Narrow(_from(_author), onPressed: () => _pickAuthor(authors)),
          ],
        ]),
        Expanded(
          child: shown.isEmpty
              ? EmptyNote(widget.files.isEmpty ? widget.none : 'No files match.')
              : ListView.builder(
                  keyboardDismissBehavior: .onDrag,
                  padding: rowsPadding(context),
                  itemCount: shown.length,
                  itemBuilder: (context, index) => _FileTile(
                    shown[index],
                    withChannel: widget.withChannel,
                    onTap: () => _open(shown, shown[index]),
                  ),
                ),
        ),
      ],
    );
  }
}

class const _FileTile(
  final FoundFile file, {
  required final bool withChannel,
  required final VoidCallback onTap,
}) extends StatelessWidget {
  /// What else can be done with it.
  Future<void> _more(BuildContext context) {
    final screen = lasting(context);
    return showActions(screen, file.name, [
      (
        LucideIcons.messageSquareText,
        'Go to message',
        () => openConversation(screen, file.channel, showing: file.postId),
      ),
      ..._fileActions(screen, file.id, file.name),
    ]);
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final where = switch (file.channel.kind) {
      _ when !withChannel => '',
      .direct || .group => ' in a message',
      _ => ' in ${listedName(file.channel)}',
    };
    final picture = switch (file.image) {
      final image? => core.image(image),
      null => null,
    };
    return Semantics(
      container: true,
      button: true,
      child: InkWell(
        onTap: onTap,
        child: Padding(
          padding: const .fromLTRB(16, 8, 4, 8),
          child: Row(
            children: [
              ClipRSuperellipse(
                borderRadius: const .all(.circular(8)),
                child: ColoredBox(
                  color: colors.surfaceContainer,
                  child: SizedBox.square(
                    dimension: 40,
                    child: switch (picture) {
                      final bytes? => Image.memory(
                        bytes,
                        fit: .cover,
                        cacheWidth: 160,
                        excludeFromSemantics: true,
                      ),
                      null => Icon(fileIcon(file.name), size: 20, color: colors.onSurfaceVariant),
                    },
                  ),
                ),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: .start,
                  children: [
                    Text(file.name, maxLines: 1, overflow: .ellipsis, style: text.bodyLarge),
                    Text.rich(
                      TextSpan(
                        children: [
                          if (file.bot) BotTag.span,
                          TextSpan(
                            text:
                                '${file.author}$where · ${Moment(file.at).short(context)}'
                                ' · ${fileSize(file.size)}',
                          ),
                        ],
                      ),
                      maxLines: 2,
                      overflow: .ellipsis,
                      style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                    ),
                  ],
                ),
              ),
              if (core.downloads[file.id] case Transfer_Moving(:final progress))
                SizedBox.square(
                  dimension: 44,
                  child: Center(child: _Progress(progress, label: 'Downloading')),
                )
              else
                IconButton(
                  tooltip: 'More for ${file.name}',
                  onPressed: () => _more(context),
                  icon: Icon(LucideIcons.ellipsis, size: 20, color: colors.onSurfaceVariant),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// A picture as large as a message shows it, which takes less memory than all
/// of it.
ImageProvider inMessage(Uint8List bytes) =>
    ResizeImage(MemoryImage(bytes), width: 1200, height: 1200, policy: .fit);

/// A message's images: one in its own shape, more as pairs of equal tiles, so
/// a handful of photos does not fill the screen. A tap shows the whole image
/// and that it is from [by].
class const AttachedImages(final List<ImageTile> images, {super.key, final String by = ''})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    void open(int index) =>
        openImages(context, images, first: index, by: List.filled(images.length, by));
    if (images case [final image]) return AttachedImage(image, onTap: () => open(0));
    return Padding(
      padding: const .only(top: 8, bottom: 4),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 480),
        child: Column(
          spacing: 8,
          children: [
            for (var index = 0; index < images.length; index += 2)
              Row(
                spacing: 8,
                children: [
                  for (final at in [index, index + 1])
                    Expanded(
                      child: at == images.length
                          ? const SizedBox.shrink()
                          : AspectRatio(
                              aspectRatio: 4 / 3,
                              child: _ImageTile(images[at], onTap: () => open(at)),
                            ),
                    ),
                ],
              ),
          ],
        ),
      ),
    );
  }
}

/// An image, in a box of its final shape from the start so nothing moves when
/// it loads.
class const AttachedImage(final ImageTile image, {super.key, required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final known = image.width > 0 && image.height > 0;
    return Padding(
      padding: const .only(top: 8, bottom: 4),
      child: ConstrainedBox(
        // Small ones keep their own size; stretched, they blur.
        constraints: BoxConstraints(
          maxWidth: known ? image.width.clamp(44, 320).toDouble() : 320,
          maxHeight: known ? image.height.clamp(44, 240).toDouble() : 240,
        ),
        child: AspectRatio(
          aspectRatio: known ? (image.width / image.height).clamp(.5, 4) : 4 / 3,
          child: _ImageTile(image, onTap: onTap),
        ),
      ),
    );
  }
}

class const _ImageTile(final ImageTile image, {required final VoidCallback onTap})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final (bytes, isMissing) = Core.watch(
      context,
      #image,
      (core) => (core.image(image), core.noImage.contains(image.fileId)),
    );
    final text = TextTheme.of(context);
    final colors = ColorScheme.of(context);
    return Semantics(
      container: true,
      excludeSemantics: true,
      onTap: onTap,
      button: true,
      image: true,
      label: image.name,
      child: GestureDetector(
        onTap: onTap,
        child: ClipRSuperellipse(
          borderRadius: const .all(.circular(10)),
          child: ColoredBox(
            color: colors.surfaceContainer,
            child: bytes == null
                ? !isMissing
                      ? null
                      : Center(
                          child: Padding(
                            padding: const .symmetric(horizontal: 8),
                            child: Text(
                              image.name,
                              maxLines: 1,
                              overflow: .ellipsis,
                              style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant),
                            ),
                          ),
                        )
                : Image(
                    image: inMessage(bytes),
                    // A very wide one shows whole, such as a chart.
                    fit: image.width > image.height * 4 ? .contain : .cover,
                    excludeFromSemantics: true,
                    errorBuilder: (_, _, _) => const SizedBox.shrink(),
                  ),
          ),
        ),
      ),
    );
  }
}

/// Shows a message's pictures over the whole screen, from [first].
Future<void> openImages(
  BuildContext context,
  List<ImageTile> images, {
  int first = 0,
  List<String> by = const [],
}) => Navigator.of(context, rootNavigator: true).push(
  PageRouteBuilder<void>(
    // What is under it shows while the picture is pulled away.
    opaque: false,
    fullscreenDialog: true,
    pageBuilder: (_, _, _) => ImageScreen(images, first, by),
    transitionsBuilder: (_, animation, _, child) =>
        FadeTransition(opacity: animation, child: child),
    transitionDuration: const Duration(milliseconds: 180),
    reverseTransitionDuration: const Duration(milliseconds: 180),
  ),
);

/// A message's pictures over the whole screen, one at a time.
class const ImageScreen(
  final List<ImageTile> images,
  final int first,

  /// Who each one is from, where that is known.
  final List<String> by, {
  super.key,
}) extends StatefulWidget {
  @override
  State<ImageScreen> createState() => _ImageScreenState();
}

class _ImageScreenState extends State<ImageScreen> {
  late final _pages = PageController(initialPage: widget.first);
  late final _zooms = [for (final _ in widget.images) TransformationController()];
  late int _at = widget.first;

  /// A finger then moves the picture, not to the next one.
  bool _zoomed = false;

  /// How far down or up it is pulled, which closes it.
  double _pulled = 0;
  bool _pulling = false;

  void _pull(DragUpdateDetails move) => setState(() {
    _pulling = true;
    _pulled += move.delta.dy;
  });

  void _letGo(DragEndDetails end) {
    if (_pulled.abs() > 110 || end.velocity.pixelsPerSecond.dy.abs() > 900) {
      Navigator.pop(context);
    } else {
      setState(() {
        _pulling = false;
        _pulled = 0;
      });
    }
  }

  /// Twice in the same place makes it larger there, or as it was.
  void _zoom(int page, Offset at) {
    _zooms[page].value = _zoomed
        ? .identity()
        : (.identity()
            ..translateByDouble(at.dx * -1.5, at.dy * -1.5, 0, 1)
            ..scaleByDouble(2.5, 2.5, 1, 1));
    setState(() => _zoomed = !_zoomed);
  }

  Offset _tapped = .zero;

  @override
  void dispose() {
    _pages.dispose();
    for (final zoom in _zooms) {
      zoom.dispose();
    }
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final image = widget.images[_at];
    return Theme(
      data: Theme.of(context).copyWith(
        appBarTheme: AppBarTheme.of(context).copyWith(
          backgroundColor: Colors.transparent,
          foregroundColor: Colors.white,
          iconTheme: const IconThemeData(color: Colors.white),
          systemOverlayStyle: SystemUiOverlayStyle.light,
        ),
      ),
      child: Scaffold(
        backgroundColor: Colors.black.withValues(alpha: 1 - (_pulled.abs() / 500).clamp(0, .7)),
        appBar: AppBar(
          titleSpacing: 0,
          title: Column(
            crossAxisAlignment: .start,
            children: [
              Text(
                image.name,
                overflow: .ellipsis,
                style: TextTheme.of(context).titleMedium!.copyWith(color: Colors.white),
              ),
              if (widget.by.elementAtOrNull(_at) case final by? when by.isNotEmpty)
                Text(
                  by,
                  overflow: .ellipsis,
                  style: TextTheme.of(context).bodySmall!.copyWith(color: Colors.white70),
                ),
            ],
          ),
          leading: IconButton(
            tooltip: 'Close',
            color: Colors.white,
            onPressed: () => Navigator.pop(context),
            icon: const Icon(LucideIcons.x),
          ),
          actions: [
            if (image.isOnWeb)
              IconButton(
                tooltip: 'Open in browser',
                color: Colors.white,
                onPressed: () => launchUrl(.parse(image.fileId), mode: .externalApplication),
                icon: const Icon(LucideIcons.externalLink),
              )
            else ...[
              if (core.linksFiles)
                IconButton(
                  tooltip: 'Copy public link',
                  color: Colors.white,
                  onPressed: () => _copyPublicLink(context, image.fileId),
                  icon: const Icon(LucideIcons.link),
                ),
              FileButtons(image.fileId, image.name, color: Colors.white),
            ],
          ],
        ),
        body: GestureDetector(
          onVerticalDragUpdate: _zoomed ? null : _pull,
          onVerticalDragEnd: _zoomed ? null : _letGo,
          child: AnimatedContainer(
            duration: _pulling ? .zero : const Duration(milliseconds: 180),
            transform: .translationValues(0, _pulled, 0),
            child: PageView.builder(
              controller: _pages,
              physics: _zoomed ? const NeverScrollableScrollPhysics() : null,
              onPageChanged: (page) => setState(() => _at = page),
              itemCount: widget.images.length,
              itemBuilder: (context, page) => GestureDetector(
                onDoubleTapDown: (tap) => _tapped = tap.localPosition,
                onDoubleTap: () => _zoom(page, _tapped),
                child: InteractiveViewer(
                  transformationController: _zooms[page],
                  maxScale: 6,
                  onInteractionEnd: (_) =>
                      setState(() => _zoomed = _zooms[page].value.getMaxScaleOnAxis() > 1.01),
                  child: Center(
                    child: switch (core.image(widget.images[page])) {
                      null when core.noImage.contains(widget.images[page].fileId) => TextButton(
                        onPressed: () => core.loadAgain(widget.images[page]),
                        style: TextButton.styleFrom(foregroundColor: Colors.white),
                        child: const Text('Could not load it. Try again'),
                      ),
                      null => const _Progress(0, label: 'Loading'),
                      final bytes => Image.memory(
                        bytes,
                        width: .infinity,
                        fit: .contain,
                        semanticLabel: widget.images[page].name,
                      ),
                    },
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// What an integration put under a message, such as a finished build.
class const IntegrationCard(final Card card, {super.key, required final PostRow post})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    final text = TextTheme.of(context);
    final quiet = text.bodySmall!.copyWith(color: colors.onSurfaceVariant);
    final title = Text(
      card.title,
      style: text.bodyLarge!.copyWith(
        fontWeight: .w600,
        color: card.link == null ? null : colors.primary,
      ),
    );
    return Column(
      crossAxisAlignment: .start,
      children: [
        Blocks(card.above),
        Container(
          margin: const .only(top: 8, bottom: 4),
          padding: const .only(left: 12),
          decoration: BoxDecoration(
            border: Border(
              left: BorderSide(
                color: switch (card.color) {
                  final color? => Color(0xff000000 | color),
                  null => colors.outlineVariant,
                },
                width: 3,
              ),
            ),
          ),
          child: Column(
            crossAxisAlignment: .start,
            spacing: 8,
            children: [
              if (card.author.isNotEmpty) Text(card.author, style: quiet),
              if (card.title.isNotEmpty)
                if (card.link case final link?)
                  Semantics(
                    container: true,
                    link: true,
                    child: InkWell(
                      onTap: () => followLink(context, link, disguise: card.disguise),
                      child: title,
                    ),
                  )
                else
                  title,
              if (card.text.isNotEmpty) Blocks(card.text),
              for (final field in card.fields)
                Column(
                  crossAxisAlignment: .start,
                  children: [
                    if (field.title.isNotEmpty) Text(field.title, style: text.labelLarge),
                    Blocks(field.text),
                  ],
                ),
              if (card.image case final image?) LinkPreview(.picture(image: image)),
              if (card.actions.isNotEmpty) CardActions(card.actions, postId: post.id),
              if (card.footer.isNotEmpty) Text(card.footer, style: quiet),
            ],
          ),
        ),
      ],
    );
  }
}
