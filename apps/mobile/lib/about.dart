import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import 'package:url_launcher/url_launcher.dart';

import 'core.dart';
import 'form.dart';
import 'parts.dart';

/// The app's version, as in `pubspec.yaml`.
const version = '1.0.0';

/// What Matty does with people's data. Both app stores link to it as well.
final privacyPolicy = Uri.parse('https://karyalabs.dev/matty/privacy#phone');

/// The licenses of the Rust parts, for the page that has Flutter's own.
/// `scripts/mobile-licenses.py` writes them.
Stream<LicenseEntry> rustLicenses() async* {
  final text = await rootBundle.loadString('assets/rust_licenses.json');
  for (final entry in jsonDecode(text) as List) {
    final {'crates': List<Object?> crates, 'text': String license} = entry as Map;
    yield LicenseEntryWithLineBreaks(crates.cast(), license);
  }
}

/// Matty's form for problems on GitHub, with the versions filled in. The form
/// is public, so nothing in it names the user or their server.
Uri problemForm(String serverVersion) => .https('github.com', '/karyalabs/matty/issues/new', {
  'template': 'bug.yml',
  'version': version,
  'diagnostics': _versions(serverVersion),
});

String _versions(String server) => [
  'Matty: $version, phone app',
  'System: ${Platform.operatingSystem} ${Platform.operatingSystemVersion}',
  if (server.isNotEmpty) 'Server: $server',
].join('\n');

/// Which Matty this is, and where to say that something is wrong with it.
class const AboutScreen({super.key}) extends StatelessWidget {
  @override
  Widget build(BuildContext context) {
    final core = Core.of(context);
    final server = core.me?.serverVersion ?? '';
    final pages = core.me?.serverPages;
    final links = [
      (LucideIcons.lifeBuoy, 'Help', pages?.help),
      (LucideIcons.fileText, 'Terms of use', pages?.terms),
      (LucideIcons.shieldCheck, 'Privacy policy', pages?.privacy),
    ];
    return Screen(
      appBar: AppBar(titleSpacing: 0, title: const Text('About Matty'), bottom: const BarLine()),
      body: ListView(
        padding: rowsPadding(context),
        children: [
          const SettingRow(LucideIcons.info, 'Version', value: version),
          if (server.isNotEmpty) SettingRow(LucideIcons.server, 'Server', value: server),
          SettingRow(
            LucideIcons.copy,
            'Copy versions',
            leads: false,
            onTap: () {
              Clipboard.setData(ClipboardData(text: _versions(server)));
              ScaffoldMessenger.of(context)
                ..hideCurrentSnackBar()
                ..showSnackBar(const SnackBar(content: Text('Versions copied')));
            },
          ),
          const Divider(),
          SettingRow(
            LucideIcons.scale,
            'Open source licenses',
            onTap: () => showLicensePage(
              context: context,
              applicationName: 'Matty',
              applicationVersion: version,
            ),
          ),
          SettingRow(
            LucideIcons.shieldCheck,
            'Privacy policy',
            onTap: () => launchUrl(privacyPolicy, mode: .externalApplication),
          ),
          SettingRow(
            LucideIcons.bug,
            'Report a problem',
            onTap: () => launchUrl(problemForm(server), mode: .externalApplication),
          ),
          const Padding(
            padding: .fromLTRB(16, 8, 16, 0),
            child: Note(
              'The report opens on GitHub, where everyone can read it. Only the versions here and '
              'your phone’s system are filled in, and nothing is sent until you submit it.',
            ),
          ),
          if (links.any((link) => link.$3 != null)) ...[
            const SizedBox(height: 16),
            const Divider(),
            ListHeading('From ${core.accounts.current?.name ?? 'your server'}'),
            for (final (icon, label, page) in links)
              if (page != null)
                SettingRow(
                  icon,
                  label,
                  onTap: () => launchUrl(.parse(page), mode: .externalApplication),
                ),
          ],
        ],
      ),
    );
  }
}
