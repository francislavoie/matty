import 'dart:async';

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// Reports a message to the team's content reviewers.
class const FlagScreen(final PostRow post, final FlagForm form, {super.key})
    extends StatefulWidget {
  @override
  State<FlagScreen> createState() => _FlagScreenState();
}

class _FlagScreenState extends State<FlagScreen> with ForAccount {
  final _comment = TextEditingController();
  String? _reason;

  /// What is missing shows once the user tried to send without it.
  bool _tried = false;

  bool get _needsComment => widget.form.commentRequired && _comment.text.trim().isEmpty;

  @override
  void initState() {
    super.initState();
    _comment.addListener(() => setState(() {}));
  }

  @override
  void dispose() {
    _comment.dispose();
    super.dispose();
  }

  Future<void> _choose() async {
    FocusManager.instance.primaryFocus?.unfocus();
    final reason = await pickOne(
      context,
      title: 'Select a reason',
      choices: [for (final reason in widget.form.reasons) (reason, reason)],
      chosen: _reason,
    );
    if (reason != null && mounted) setState(() => _reason = reason);
  }

  void _send() {
    final reason = _reason;
    if (reason == null || _needsComment) return setState(() => _tried = true);
    if (!mayGo('Report it again.')) return;
    rust.flagMessage(
      account: account,
      postId: widget.post.id,
      reason: reason,
      comment: _comment.text,
    );
    ScaffoldMessenger.of(context)
        .showSnackBar(const SnackBar(content: Text('Message sent to Content Reviewers.')));
    Navigator.pop(context);
  }

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    final post = widget.post;
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Quarantine for Review', overflow: .ellipsis),
        bottom: const BarLine(),
      ),
      body: ListView(
        keyboardDismissBehavior: .onDrag,
        padding: pagePadding(context),
        children: [
          const Note('Quarantined messages will be sent to Content Reviewers for review.'),
          const SizedBox(height: 16),
          Labeled(
            label: 'Message to be quarantined',
            child: Container(
              padding: const .all(12),
              decoration: BoxDecoration(
                border: .all(color: ColorScheme.of(context).outlineVariant),
                borderRadius: .circular(10),
              ),
              child: Column(
                crossAxisAlignment: .stretch,
                children: [
                  Text.rich(
                    TextSpan(
                      children: [
                        if (post.bot) BotTag.span,
                        TextSpan(text: post.author),
                      ],
                    ),
                    style: text.bodyLarge!.copyWith(fontWeight: .w600),
                  ),
                  if (post.source.isNotEmpty)
                    Text(post.source, maxLines: 4, overflow: .ellipsis, style: text.bodyLarge),
                ],
              ),
            ),
          ),
          const SizedBox(height: 16),
          Labeled(
            label: 'Reason for quarantining this message',
            problem: _tried && _reason == null
                ? 'Please select a reason for quarantining this message.'
                : null,
            child: ChoiceBox(
              _reason ?? '',
              hint: 'Select a reason',
              icon: LucideIcons.chevronDown,
              onTap: _choose,
            ),
          ),
          const SizedBox(height: 16),
          LabeledField(
            label: 'Comment (${widget.form.commentRequired ? 'required' : 'optional'})',
            controller: _comment,
            hint: 'Describe your concern…',
            problem: _tried && _needsComment
                ? 'Please add a comment explaining why you’re quarantining this message.'
                : null,
            long: true,
            sentences: true,
          ),
          const SizedBox(height: 24),
          MainButton('Submit', busy: false, onPressed: _send),
        ],
      ),
    );
  }
}
