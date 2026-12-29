import 'package:material_ui/material_ui.dart';

import 'core.dart';
import 'message.dart';
import 'parts.dart';
import 'src/rust/api/actions.dart' as rust;
import 'src/rust/api/rows.dart';

/// The server's terms of service, in place of everything else until the user
/// accepts them. Who does not is signed out.
class const TermsScreen(final CoreEvent_Terms terms, {super.key}) extends StatefulWidget {
  @override
  State<TermsScreen> createState() => _TermsScreenState();
}

class _TermsScreenState extends State<TermsScreen> {
  bool _busy = false;

  Future<void> _agree() async {
    final core = Core.read(context);
    setState(() => _busy = true);
    rust.answerTerms(termsId: widget.terms.id, accepted: true);
    // Accepting them closes this.
    await core.answered(() => !mounted, const Duration(seconds: 30));
    if (mounted) setState(() => _busy = false);
  }

  Future<void> _disagree() async {
    final core = Core.read(context);
    setState(() => _busy = true);
    rust.answerTerms(termsId: widget.terms.id, accepted: false);
    await core.signOut();
    core.failures.add(
      'You must agree to the terms of use before accessing ${widget.terms.site}. '
      'Please contact your System Administrator for more details.',
    );
  }

  @override
  Widget build(BuildContext context) => Screen(
    appBar: AppBar(title: const Text('Terms of Service'), bottom: const BarLine()),
    body: Column(
      children: [
        Expanded(
          child: ListView(padding: const .all(16), children: [Blocks(widget.terms.blocks)]),
        ),
        const Divider(),
        SafeArea(
          top: false,
          child: Padding(
            padding: const .all(16),
            child: Row(
              spacing: 16,
              children: [
                Expanded(
                  child: OutlinedButton(
                    onPressed: _busy ? null : _disagree,
                    child: const Text('I Disagree'),
                  ),
                ),
                Expanded(
                  child: FilledButton(
                    onPressed: _busy ? null : _agree,
                    child: const Text('I Agree'),
                  ),
                ),
              ],
            ),
          ),
        ),
      ],
    ),
  );
}
