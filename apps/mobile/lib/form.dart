import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'theme.dart';

/// A labeled box to type in, with what is wrong below it.
class const LabeledField({
  super.key,
  required final String label,
  required final TextEditingController controller,
  final String? hint,
  final String? problem,

  /// Something to know about it, below the box.
  final String? note,

  /// It can be read but not changed.
  final bool locked = false,
  final TextInputType? keyboard,
  final TextInputAction? action,
  final List<String>? autofill,
  final int? digits,
  final bool hidden = false,
  final bool autofocus = false,
  final FocusNode? focus,

  /// Names and titles, where each word starts with a capital.
  final bool words = false,

  /// Something said in sentences.
  final bool sentences = false,

  /// More than one line can be written.
  final bool long = false,
  final Widget? end,

  /// Something to press at the end of the label's line. It is as high as the
  /// space above the line too, which is then part of this.
  final Widget? beside,
  final VoidCallback? onSubmitted,
  final ValueChanged<String>? onChanged,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    spacing: 8,
    children: [
      Wrap(
        alignment: .spaceBetween,
        crossAxisAlignment: .end,
        children: [
          Padding(
            padding: .only(top: beside == null ? 0 : 16),
            child: ExcludeSemantics(child: Text(label, style: TextTheme.of(context).labelLarge)),
          ),
          // The keyboard's Next goes from field to field.
          if (beside case final beside?) ExcludeFocusTraversal(child: beside),
        ],
      ),
      Semantics(
        container: true,
        label: label,
        child: TextField(
          controller: controller,
          focusNode: focus,
          readOnly: locked,
          enableInteractiveSelection: !locked,
          style: locked
              ? TextTheme.of(context).bodyLarge!
                    .copyWith(color: ColorScheme.of(context).onSurfaceVariant)
              : null,
          autofocus: autofocus,
          obscureText: hidden,
          minLines: 1,
          maxLines: long ? 6 : 1,
          autocorrect: false,
          textCapitalization: words ? .words : (sentences ? .sentences : .none),
          enableSuggestions: false,
          keyboardType: keyboard,
          textInputAction: action,
          autofillHints: autofill,
          inputFormatters: [
            if (digits case final digits?) ...[
              FilteringTextInputFormatter.digitsOnly,
              LengthLimitingTextInputFormatter(digits),
            ],
          ],
          onChanged: onChanged,
          // The keyboard stays up, for what has to be put right.
          onEditingComplete: onSubmitted == null ? null : () {},
          onSubmitted: (_) => onSubmitted?.call(),
          decoration: InputDecoration(
            hintText: hint,
            suffixIcon: end,
            suffixIconConstraints: const BoxConstraints(),
            contentPadding: const .symmetric(horizontal: 12, vertical: fieldInset),
            border: const OutlineInputBorder(borderRadius: .all(.circular(10)), borderSide: .none),
          ),
        ),
      ),
      if (problem case final problem?) Problem(problem),
      if (note case final note?) Note(note),
    ],
  );
}

/// Something other than a box to type in, with its label above and what is
/// wrong below.
class const Labeled({
  super.key,
  required final String label,
  final String? problem,
  final String? note,
  required final Widget child,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    explicitChildNodes: true,
    label: label,
    child: Column(
      crossAxisAlignment: .stretch,
      spacing: 8,
      children: [
        ExcludeSemantics(child: Text(label, style: TextTheme.of(context).labelLarge)),
        child,
        if (problem case final problem?) Problem(problem),
        if (note case final note?) Note(note),
      ],
    ),
  );
}

/// Looks like a box to type in. A tap opens what to choose from.
class const ChoiceBox(
  final String value, {
  super.key,
  required final String hint,
  required final IconData icon,
  required final VoidCallback onTap,
  final VoidCallback? onClear,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final colors = ColorScheme.of(context);
    return Material(
      color: colors.surfaceContainer,
      borderRadius: .circular(10),
      clipBehavior: .antiAlias,
      child: Row(
        children: [
          Expanded(
            child: Semantics(
              button: true,
              child: InkWell(
                onTap: onTap,
                child: Container(
                  constraints: const BoxConstraints(minHeight: 44),
                  // As far in as what is typed in a box.
                  padding: const .symmetric(horizontal: 12, vertical: fieldInset),
                  alignment: .centerLeft,
                  child: Text(
                    value.isEmpty ? hint : value,
                    style: TextTheme.of(context).bodyLarge!
                        .copyWith(color: value.isEmpty ? colors.onSurfaceVariant : null),
                  ),
                ),
              ),
            ),
          ),
          if (value.isNotEmpty && onClear != null)
            IconButton(
              tooltip: 'Clear',
              onPressed: onClear,
              icon: Icon(LucideIcons.x, size: 20, color: colors.onSurfaceVariant),
            )
          else
            Padding(
              padding: const .only(right: 12),
              child: Icon(icon, size: 20, color: colors.onSurfaceVariant),
            ),
        ],
      ),
    );
  }
}

/// Something to know, in quiet text.
class const Note(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Text(
    text,
    style: TextTheme.of(context).bodySmall!
        .copyWith(color: ColorScheme.of(context).onSurfaceVariant),
  );
}

/// A note above the rows of a screen, about all of them. With the 8 that a row
/// has inside, as much is below it as above.
class const RowsNote(final String text, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) =>
      Padding(padding: const .fromLTRB(16, 16, 16, 8), child: Note(text));
}

/// What is wrong, in red.
class const Problem(final String message, {super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: true,
    child: Text(
      message,
      style: TextTheme.of(context).bodySmall!.copyWith(color: ColorScheme.of(context).error),
    ),
  );
}

/// The screen's one filled button, which shows that it is working.
class const MainButton(
  final String label, {
  super.key,
  required final bool busy,
  required final VoidCallback onPressed,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => FilledButton(
    onPressed: busy ? null : onPressed,
    child: busy
        ? SizedBox.square(
            dimension: 20,
            child: CircularProgressIndicator.adaptive(semanticsLabel: label),
          )
        : Text(label),
  );
}

/// What the server shows only once, to copy it. The last of [values] is what
/// the user is here for.
class const ShownOnce(final String about, {super.key, required final Map<String, String> values})
    extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    void copy(String name) {
      Clipboard.setData(ClipboardData(text: values[name]!));
      ScaffoldMessenger.of(context)
        ..hideCurrentSnackBar()
        ..showSnackBar(SnackBar(content: Text('$name copied.')));
    }

    Widget box(String name) => Container(
      constraints: const BoxConstraints(minHeight: 44),
      padding: const .only(left: 12),
      decoration: BoxDecoration(
        color: ColorScheme.of(context).surfaceContainer,
        borderRadius: .circular(10),
      ),
      child: Row(
        children: [
          Expanded(
            child: Padding(
              padding: const .symmetric(vertical: fieldInset),
              child: Text(values[name]!, style: TextTheme.of(context).bodyLarge),
            ),
          ),
          if (name == values.keys.last)
            const SizedBox(width: 12)
          else
            IconButton(
              tooltip: 'Copy ${_inside(name)}',
              onPressed: () => copy(name),
              icon: const Icon(LucideIcons.copy, size: 20),
            ),
        ],
      ),
    );

    return Column(
      crossAxisAlignment: .stretch,
      spacing: 16,
      children: [
        Text(about),
        for (final name in values.keys)
          values.length == 1 ? box(name) : Labeled(label: name, child: box(name)),
        FilledButton(
          onPressed: () => copy(values.keys.last),
          child: Text('Copy ${_inside(values.keys.last)}'),
        ),
        TextButton(onPressed: () => Navigator.pop(context), child: const Text('Done')),
      ],
    );
  }

  /// A name in the middle of a sentence.
  String _inside(String name) =>
      name.startsWith(RegExp('[A-Z]{2}')) ? name : name[0].toLowerCase() + name.substring(1);
}

/// Words in rows, each with a way to remove it, and a box below to add one.
class const WordRows(
  final List<String> words, {
  super.key,
  required final TextEditingController controller,

  /// What the box is called, and what its button does.
  required final String label,
  required final String add,
  final String? problem,
  required final VoidCallback onAdd,
  required final ValueChanged<String> onRemove,
}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: .stretch,
    children: [
      for (final word in words)
        ListTile(
          minTileHeight: 52,
          contentPadding: const .only(left: 16, right: 4),
          title: Text(word),
          trailing: IconButton(
            tooltip: 'Remove $word',
            onPressed: () => onRemove(word),
            icon: const Icon(LucideIcons.x, size: 20),
          ),
        ),
      Padding(
        padding: const .fromLTRB(16, 16, 16, 0),
        child: LabeledField(
          label: label,
          controller: controller,
          action: .done,
          problem: problem,
          onSubmitted: onAdd,
          end: IconButton(
            tooltip: add,
            onPressed: onAdd,
            icon: const Icon(LucideIcons.plus, size: 20),
          ),
        ),
      ),
    ],
  );
}
