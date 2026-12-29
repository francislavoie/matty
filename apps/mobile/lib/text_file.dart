import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'code.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/attachments.dart';

/// A text or code file, to read without leaving Matty.
class const TextFileScreen(
  final TextFile file, {
  super.key,
  required final String name,

  /// Null where files may not leave the app.
  required final ValueChanged<BuildContext>? onShare,
}) extends StatefulWidget {
  @override
  State<TextFileScreen> createState() => _TextFileScreenState();
}

class _TextFileScreenState extends State<TextFileScreen> {
  /// Shows the file as it is, rather than what it stands for.
  late bool _source = widget.file.shown.isEmpty;

  @override
  Widget build(BuildContext context) {
    final TextFile(:source, :sourceNote, :prose, :shown, :shownNote) = widget.file;
    final code = CodeText(source, language: widget.name.split('.').last, height: 1.4);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.name, maxLines: 1, overflow: .ellipsis),
        bottom: const BarLine(),
        actions: [
          if (shown.isNotEmpty)
            IconButton(
              tooltip: _source ? 'Show formatted' : 'Show as written',
              onPressed: () => setState(() => _source = !_source),
              icon: Icon(_source ? LucideIcons.eye : LucideIcons.codeXml),
            ),
          if (widget.onShare case final share?)
            Builder(
              builder: (context) => IconButton(
                tooltip: 'Share or save',
                onPressed: () => share(context),
                icon: const Icon(LucideIcons.share),
              ),
            ),
        ],
      ),
      body: source.trim().isEmpty
          ? const EmptyNote('This file is empty.')
          : SelectionArea(
              child: ListView(
                key: ValueKey(_source),
                padding: .fromLTRB(0, 12, 0, 12 + MediaQuery.paddingOf(context).bottom),
                children: [
                  if (_source ? sourceNote : shownNote case final note?)
                    Padding(
                      padding: const .fromLTRB(16, 0, 16, 12),
                      child: Text(
                        note,
                        style: TextTheme.of(context).bodySmall!
                            .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
                      ),
                    ),
                  if (_source && !prose)
                    SingleChildScrollView(
                      scrollDirection: .horizontal,
                      padding: const .symmetric(horizontal: 16),
                      child: code,
                    )
                  else
                    Padding(
                      padding: const .symmetric(horizontal: 16),
                      child: _source ? code : Blocks(shown),
                    ),
                ],
              ),
            ),
    );
  }
}
