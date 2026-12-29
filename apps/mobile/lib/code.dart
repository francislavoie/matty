import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'message.dart';
import 'parts.dart';
import 'src/rust/api/code.dart';

/// Code in the colors of its language, once Rust has read it. Only the colors
/// come later: the text is there at once and stays where it is.
class const CodeText(
  final String code, {
  super.key,

  /// What follows the three backticks, or a file's extension.
  required final String language,
  final double? height,
}) extends StatefulWidget {
  @override
  State<CodeText> createState() => _CodeTextState();
}

class _CodeTextState extends State<CodeText> {
  /// The last ones read, so that scrolling back to one shows it as it was.
  static final _read = <(String, String), List<CodePiece>?>{};

  @override
  void initState() {
    super.initState();
    _look();
  }

  @override
  void didUpdateWidget(CodeText old) {
    super.didUpdateWidget(old);
    if ((old.language, old.code) != (widget.language, widget.code)) _look();
  }

  void _look() {
    final key = (widget.language, widget.code);
    if (widget.language.isEmpty || _read.containsKey(key)) return;
    unawaited(
      colorCode(language: widget.language, code: widget.code).then((pieces) {
        if (_read.length >= 40) _read.remove(_read.keys.first);
        _read[key] = pieces;
        if (mounted) setState(() {});
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    // Off the scale: code is read by its columns, so more of a line fits.
    final style = mono.copyWith(fontSize: 13, height: widget.height);
    final pieces = _read[(widget.language, widget.code)];
    if (pieces == null) return Text(widget.code, style: style);
    final dark = Theme.of(context).brightness == .dark;
    return Text.rich(
      style: style,
      TextSpan(
        children: [
          for (final CodePiece(:text, :look) in pieces)
            TextSpan(
              text: text,
              style: switch (_color(look, dark: dark)) {
                final color? => TextStyle(color: Color(color)),
                null => null,
              },
            ),
        ],
      ),
    );
  }
}

/// All of the code in a message, to read, select or copy.
class const WholeCode(final String code, {super.key, required final String language})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(
      titleSpacing: 0,
      title: const Text('Code'),
      bottom: const BarLine(),
      actions: [
        IconButton(
          tooltip: 'Copy code',
          onPressed: () {
            Clipboard.setData(ClipboardData(text: code));
            ScaffoldMessenger.of(context)
                .showSnackBar(const SnackBar(content: Text('Code copied')));
          },
          icon: const Icon(LucideIcons.copy),
        ),
      ],
    ),
    body: SelectionArea(
      child: ListView(
        padding: .fromLTRB(0, 12, 0, 12 + MediaQuery.paddingOf(context).bottom),
        children: [
          SingleChildScrollView(
            scrollDirection: .horizontal,
            padding: const .symmetric(horizontal: 16),
            child: CodeText(code, language: language, height: 1.4),
          ),
        ],
      ),
    ),
  );
}

/// Each reads well on the background code has.
int? _color(CodeLook look, {required bool dark}) => switch (look) {
  .plain => null,
  .comment => dark ? 0xff9da7b3 : 0xff59636e,
  .keyword => dark ? 0xffff7b72 : 0xffb3202c,
  .text => dark ? 0xffa5d6ff : 0xff0a3069,
  .value => dark ? 0xff79c0ff : 0xff0550ae,
  .function => dark ? 0xffd2a8ff : 0xff7a3fd0,
  .type => dark ? 0xffffa657 : 0xff8a3d00,
  .tag => dark ? 0xff7ee787 : 0xff116329,
};
