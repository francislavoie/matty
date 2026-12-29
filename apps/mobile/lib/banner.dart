import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'message.dart';
import 'src/rust/api/rows.dart';

/// What an admin wants everyone to read, in the colors they chose. A long one
/// is cut until it is tapped.
class const BannerLine(final AdminNote banner, {super.key, final VoidCallback? onClose})
    extends StatefulWidget {
  @override
  State<BannerLine> createState() => _BannerLineState();
}

class _BannerLineState extends State<BannerLine> {
  bool _whole = false;

  @override
  Widget build(BuildContext context) {
    final AdminNote(:spans, :color, :textColor) = widget.banner;
    final words = Color(0xff000000 | textColor);
    final theme = Theme.of(context);
    return Theme(
      // Links are underlined, as their usual color may not show on this one.
      data: theme.copyWith(colorScheme: theme.colorScheme.copyWith(primary: words)),
      child: ColoredBox(
        color: Color(0xff000000 | color),
        child: Row(
          crossAxisAlignment: .start,
          children: [
            Expanded(
              child: GestureDetector(
                behavior: .opaque,
                onTap: () => setState(() => _whole = !_whole),
                child: Padding(
                  padding: .fromLTRB(16, 12, widget.onClose == null ? 16 : 0, 12),
                  child: DefaultTextStyle.merge(
                    style: theme.textTheme.bodyMedium!.copyWith(color: words),
                    child: SpanText(spans, maxLines: _whole ? null : 2, underlined: true),
                  ),
                ),
              ),
            ),
            if (widget.onClose case final close?) ...[
              IconButton(
                tooltip: 'Close announcement',
                onPressed: close,
                icon: Icon(LucideIcons.x, size: 20, color: words),
              ),
              const SizedBox(width: 4),
            ],
          ],
        ),
      ),
    );
  }
}
