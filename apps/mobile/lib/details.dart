import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'integrations.dart';
import 'links.dart';
import 'parts.dart';
import 'src/rust/api/details.dart' as rust;
import 'src/rust/api/integrations.dart';
import 'src/rust/api/rows.dart';

/// What an admin added to someone's profile, such as a department.
class const DetailsScreen(final PersonRow person, {super.key}) extends StatefulWidget {
  @override
  State<DetailsScreen> createState() => _DetailsScreenState();
}

class _DetailsScreenState extends State<DetailsScreen> with Waits {
  List<rust.Detail>? _rows;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    final core = Core.read(context);
    final id = widget.person.id;
    final found = await core.answer(
      core.details.stream.where((found) => found.userId == id),
      () => rust.loadDetails(userId: id),
    );
    if (mounted && found != null) setState(() => _rows = found.rows);
  }

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    final colors = ColorScheme.of(context);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: Text(widget.person.name, overflow: .ellipsis),
        bottom: const BarLine(),
      ),
      body: switch (_rows) {
        null => waiting(),
        [] => const EmptyNote('Nothing more is known about them.'),
        final rows => ListView(
          padding: rowsPadding(context),
          children: [
            for (final rust.Detail(:label, :value, :link) in rows)
              ListTile(
                title: Text(label, style: text.bodySmall!.copyWith(color: colors.onSurfaceVariant)),
                subtitle: Text(
                  value.isEmpty ? 'Not set' : value,
                  style: text.bodyLarge!.copyWith(
                    color: link != null
                        ? colors.primary
                        : value.isEmpty
                        ? colors.onSurfaceVariant
                        : colors.onSurface,
                  ),
                ),
                onTap: link == null ? null : () => followLink(context, link, disguise: null),
              ),
          ],
        ),
      },
    );
  }
}

/// One of the user's own details while it is changed.
class DetailField(final rust.OwnDetail detail) {
  late final text = TextEditingController(text: detail.text);
  late List<Choice> chosen = detail.chosen;

  bool get locked => detail.input == .admin || detail.input == .signIn;

  /// What it becomes, or null when it stays as it is.
  rust.DetailChange? get change {
    final before = {for (final choice in detail.chosen) choice.value};
    final now = {for (final choice in chosen) choice.value};
    final same = now.length == before.length && now.containsAll(before);
    return switch (detail.input) {
      .admin || .signIn => null,
      .one => same ? null : rust.DetailChange(id: detail.id, text: now.firstOrNull ?? ''),
      .many => same ? null : rust.DetailChange(id: detail.id, text: '', many: [...now]),
      _ when text.text.trim() == detail.text => null,
      _ => rust.DetailChange(id: detail.id, text: text.text.trim()),
    };
  }

  void dispose() => text.dispose();
}

/// Where one of the user's own details is changed.
class const DetailBox(final DetailField field, {super.key, required final VoidCallback onChanged})
    extends StatelessWidget {
  Future<void> _choose(BuildContext context) async {
    final picked = await choose(
      context,
      title: field.detail.label,
      list: ChoiceList(source: .listed, listed: field.detail.choices, start: const []),
      chosen: field.chosen,
      many: field.detail.input == .many,
      none: true,
    );
    if (picked == null) return;
    field.chosen = picked;
    onChanged();
  }

  @override
  Widget build(BuildContext context) {
    final detail = field.detail;
    return switch (detail.input) {
      .one || .many => Labeled(
        label: detail.label,
        child: ChoiceBox(
          [for (final choice in field.chosen) choice.label].join(', '),
          hint: 'None',
          icon: LucideIcons.chevronDown,
          onTap: () => _choose(context),
        ),
      ),
      final input => LabeledField(
        label: detail.label,
        controller: field.text,
        locked: field.locked,
        note: switch (input) {
          .admin => 'Your admin manages this.',
          .signIn => managedElsewhere,
          _ => null,
        },
        keyboard: switch (input) {
          .phone => .phone,
          .url => .url,
          .email => .emailAddress,
          _ => null,
        },
        sentences: input == .text,
        action: .done,
      ),
    };
  }
}

/// What the service the user signs in through keeps to itself.
const managedElsewhere = 'Your sign-in service manages this. Change it there.';
