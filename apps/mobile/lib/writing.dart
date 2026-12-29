import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'src/rust/api/writing.dart' as rust;

/// What can be done to the text that is selected, or to what is written next.
const textFormats = [
  (rust.TextFormat.bold, 'Bold', LucideIcons.bold),
  (rust.TextFormat.italic, 'Italic', LucideIcons.italic),
  (rust.TextFormat.strikethrough, 'Strikethrough', LucideIcons.strikethrough),
  (rust.TextFormat.code, 'Code', LucideIcons.code),
  (rust.TextFormat.quote, 'Quote', LucideIcons.textQuote),
  (rust.TextFormat.bullets, 'Bulleted list', LucideIcons.list),
  (rust.TextFormat.numbers, 'Numbered list', LucideIcons.listOrdered),
];

/// The phone's own menu over a text box, with formats for what is selected.
/// [onPicture] pastes the picture that was copied, when there is one.
Widget formatMenu(BuildContext context, EditableTextState box, {VoidCallback? onPicture}) {
  final TextEditingValue(:selection) = box.textEditingValue;
  final formats = [
    if (onPicture != null)
      (
        'Paste picture',
        () {
          box.hideToolbar();
          onPicture();
        },
      ),
    if (selection.isValid && !selection.isCollapsed)
      for (final (format, label, _) in textFormats)
        (
          label,
          () {
            box.userUpdateTextEditingValue(formatted(box.textEditingValue, format), .toolbar);
            box.hideToolbar();
          },
        ),
  ];
  if (SystemContextMenu.isSupportedByField(box)) {
    final items = SystemContextMenu.getDefaultItems(box);
    // The user came for these more often than to look words up.
    final at = items.indexWhere(
      (item) =>
          item is IOSSystemContextMenuItemLookUp ||
          item is IOSSystemContextMenuItemSearchWeb ||
          item is IOSSystemContextMenuItemShare,
    );
    return SystemContextMenu.editableText(
      editableTextState: box,
      items: [...items]
        ..insertAll(at < 0 ? items.length : at, [
          for (final (label, act) in formats)
            IOSSystemContextMenuItemCustom(title: label, onPressed: act),
        ]),
    );
  }
  return AdaptiveTextSelectionToolbar.buttonItems(
    anchors: box.contextMenuAnchors,
    buttonItems: [
      ...box.contextMenuButtonItems,
      for (final (label, act) in formats) ContextMenuButtonItem(label: label, onPressed: act),
    ],
  );
}

/// What is written, once [format] is put on what is selected or taken off it.
TextEditingValue formatted(TextEditingValue value, rust.TextFormat format) {
  final TextEditingValue(:text, :selection) = value;
  final at = selection.isValid ? selection : TextSelection.collapsed(offset: text.length);
  final rust.Selected(:before, :selected, :after) = rust.formatText(
    text: rust.Selected(
      before: at.textBefore(text),
      selected: at.textInside(text),
      after: at.textAfter(text),
    ),
    format: format,
  );
  return TextEditingValue(
    text: '$before$selected$after',
    selection: TextSelection(
      baseOffset: before.length,
      extentOffset: before.length + selected.length,
    ),
  );
}
