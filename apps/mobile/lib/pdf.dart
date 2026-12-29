import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'parts.dart';

const _channel = MethodChannel('matty/guard');

/// The shape of each page of a PDF, as its height for a width of 1. Null when
/// the phone cannot read it.
Future<List<double>?> pdfPages(String path) async {
  try {
    return await _channel.invokeListMethod<double>('pages', {'path': path});
  } on PlatformException {
    return null;
  }
}

/// Opens a file of Matty's in the iPhone's own preview, or on Android in the
/// app that is for its kind, after its own player for videos. Whether there is one.
Future<bool> openElsewhere(String path) async =>
    await _channel.invokeMethod<bool>('view', {'path': path}) ?? false;

/// Puts a file of Matty's where an Android phone keeps the user's own: `saved`,
/// `canceled` or `failed`.
Future<String> saveOnPhone(String path) async {
  try {
    return await _channel.invokeMethod<String>('save', {'path': path}) ?? 'failed';
  } on PlatformException {
    return 'failed';
  }
}

/// A PDF to read without leaving Matty, for servers that keep files inside.
class const PdfScreen(
  final String path, {
  super.key,
  required final String name,
  required final List<double> pages,
}) extends StatefulWidget {
  @override
  State<PdfScreen> createState() => _PdfScreenState();
}

class _PdfScreenState extends State<PdfScreen> {
  final _zoom = TransformationController();

  /// A finger then moves around the page, not to the next one.
  bool _zoomed = false;

  @override
  void dispose() {
    _zoom.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: Text(widget.name, maxLines: 1, overflow: .ellipsis),
      bottom: const BarLine(),
    ),
    // So that the white pages stand out.
    body: ColoredBox(
      color: ColorScheme.of(context).surfaceContainer,
      child: InteractiveViewer(
        transformationController: _zoom,
        maxScale: 5,
        panEnabled: _zoomed,
        onInteractionEnd: (_) => setState(() => _zoomed = _zoom.value.getMaxScaleOnAxis() > 1.01),
        child: ListView.separated(
          physics: _zoomed ? const NeverScrollableScrollPhysics() : null,
          padding: .fromLTRB(12, 12, 12, 12 + MediaQuery.paddingOf(context).bottom),
          itemCount: widget.pages.length,
          separatorBuilder: (_, _) => const SizedBox(height: 12),
          itemBuilder: (context, index) => AspectRatio(
            aspectRatio: 1 / widget.pages[index],
            child: _Page(widget.path, index, of: widget.pages.length),
          ),
        ),
      ),
    ),
  );
}

class const _Page(final String path, final int index, {required final int of})
    extends StatefulWidget {
  @override
  State<_Page> createState() => _PageState();
}

class _PageState extends State<_Page> {
  Uint8List? _picture;
  bool _asked = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_asked) return;
    _asked = true;
    // Sharp enough to look closer.
    final width = MediaQuery.widthOf(context) * MediaQuery.devicePixelRatioOf(context) * 1.5;
    _draw(width.clamp(600, 2400));
  }

  Future<void> _draw(double width) async {
    final about = {'path': widget.path, 'index': widget.index, 'width': width.roundToDouble()};
    try {
      final picture = await _channel.invokeMethod<Uint8List>('page', about);
      if (mounted) setState(() => _picture = picture);
    } on PlatformException {
      // The page stays empty.
    }
  }

  @override
  Widget build(BuildContext context) => Semantics(
    label: 'Page ${widget.index + 1} of ${widget.of}',
    image: true,
    child: ColoredBox(
      color: Colors.white,
      child: switch (_picture) {
        final picture? => Image.memory(picture, fit: .fill, excludeFromSemantics: true),
        null => null,
      },
    ),
  );
}
