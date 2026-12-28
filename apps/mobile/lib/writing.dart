import 'package:material_ui/material_ui.dart';

import 'src/rust/api/writing.dart' as rust;

const _formats = [
  (rust.TextFormat.bold, 'Bold'),
  (rust.TextFormat.italic, 'Italic'),
  (rust.TextFormat.strikethrough, 'Strikethrough'),
  (rust.TextFormat.code, 'Code'),
  (rust.TextFormat.quote, 'Quote'),
  (rust.TextFormat.bullets, 'Bulleted list'),
  (rust.TextFormat.numbers, 'Numbered list'),
];

/// The phone's own menu over a text box, with formats for what is selected.
Widget formatMenu(BuildContext context, EditableTextState box) {
  final TextEditingValue(:text, :selection) = box.textEditingValue;
  final formats = [
    if (selection.isValid && !selection.isCollapsed)
      for (final (format, label) in _formats) (label, () => _format(box, format, text, selection)),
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

void _format(EditableTextState box, rust.TextFormat format, String text, TextSelection selection) {
  final rust.Selected(:before, :selected, :after) = rust.formatText(
    text: rust.Selected(
      before: selection.textBefore(text),
      selected: selection.textInside(text),
      after: selection.textAfter(text),
    ),
    format: format,
  );
  box.userUpdateTextEditingValue(
    TextEditingValue(
      text: '$before$selected$after',
      selection: TextSelection(
        baseOffset: before.length,
        extentOffset: before.length + selected.length,
      ),
    ),
    .toolbar,
  );
  box.hideToolbar();
}
