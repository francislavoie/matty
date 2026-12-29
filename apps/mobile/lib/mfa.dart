import 'dart:async';

import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';
import 'theme.dart';
import 'src/rust/api/you.dart' as rust;

/// Opens [MfaScreen] once the server has made a new key, or takes too long.
Future<void> openMfa(BuildContext context) {
  final core = Core.read(context);
  return openList(
    context,
    load: () {
      core.mfaKey = null;
      rust.newMfaKey();
    },
    ready: () => core.mfaKey != null,
    builder: (_) => const MfaScreen(),
  );
}

/// Turns multi-factor authentication on: a key goes into an authenticator app,
/// and a code from that app proves it. [openMfa] opens it.
class const MfaScreen({super.key}) extends StatefulWidget {
  @override
  State<MfaScreen> createState() => _MfaScreenState();
}

class _MfaScreenState extends State<MfaScreen> with Waits {
  final _code = TextEditingController();
  late final StreamSubscription<bool> _changed;
  late final StreamSubscription<String> _refused;
  String? _problem;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    final core = Core.read(context);
    _changed = core.mfaChanged.stream.listen((on) {
      if (!mounted || !on) return;
      say(context, 'Multi-factor authentication is on.');
      Navigator.pop(context);
    });
    _refused = core.failures.stream.listen((_) => setState(() => _busy = false));
  }

  @override
  void dispose() {
    _changed.cancel();
    _refused.cancel();
    _code.dispose();
    super.dispose();
  }

  void _turnOn() {
    if (_code.text.length < 6) {
      setState(() => _problem = 'Enter the 6-digit code from your authenticator app.');
      return;
    }
    ScaffoldMessenger.of(context).removeCurrentSnackBar();
    rust.setMfa(on_: true, code: _code.text);
    setState(() {
      _problem = null;
      _busy = true;
    });
  }

  void _say(String text) => say(context, text);

  Future<void> _openApp(String link) async {
    var opened = false;
    try {
      opened = await launchUrl(.parse(link), mode: .externalApplication);
    } on PlatformException {
      // No app takes it.
    }
    if (!opened && mounted) _say('No authenticator app opened. Copy the key into yours.');
  }

  @override
  Widget build(BuildContext context) {
    final text = TextTheme.of(context);
    return Screen(
      appBar: AppBar(
        titleSpacing: 0,
        title: const Text('Multi-factor authentication'),
        bottom: const BarLine(),
      ),
      body: switch (Core.of(context).mfaKey) {
        null => waiting(),
        final made => ListView(
          keyboardDismissBehavior: .onDrag,
          padding: pagePadding(context),
          children: [
            Column(
              crossAxisAlignment: .stretch,
              spacing: 16,
              children: [
                const Text(
                  'Signing in will ask for a code from an authenticator app as well as your '
                  'password. Add this key to the app, then enter the code it shows.',
                ),
                Container(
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
                          child: Semantics(
                            label: 'Key',
                            child: Text(_inFours(made.key), style: text.bodyLarge),
                          ),
                        ),
                      ),
                      IconButton(
                        tooltip: 'Copy key',
                        onPressed: () {
                          Clipboard.setData(ClipboardData(text: made.key));
                          _say('Key copied.');
                        },
                        icon: const Icon(LucideIcons.copy, size: 20),
                      ),
                    ],
                  ),
                ),
                OutlinedButton(
                  onPressed: () => _openApp(made.link),
                  child: const Text('Open authenticator app', textAlign: .center),
                ),
                LabeledField(
                  label: 'Code from the app',
                  controller: _code,
                  problem: _problem,
                  keyboard: .number,
                  autofill: const [AutofillHints.oneTimeCode],
                  digits: 6,
                  action: .done,
                  onSubmitted: _turnOn,
                ),
                MainButton('Turn on', busy: _busy, onPressed: _turnOn),
              ],
            ),
          ],
        ),
      },
    );
  }
}

/// A key in groups of four, which are easier to type.
String _inFours(String key) => [
  for (var at = 0; at < key.length; at += 4)
    key.substring(at, at + 4 < key.length ? at + 4 : key.length),
].join(' ');
