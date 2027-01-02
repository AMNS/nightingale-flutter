// Help > Report a Problem and Request a Feature: forms for a new issue on GitHub. The original
// has nothing like it. They can be sent by email too, without an account there.

import 'dart:io' show Platform;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'about.dart' show fullVersion, appSource;
import 'dialog_keys.dart';
import 'file_dialogs.dart' show openInViewer;

/// `services/report-mail` makes issues of what comes here.
const reportEmail = 'report@ngale.app';

/// That looks for this, and leaves it out.
const reportNotice =
    'What you write below will be public on GitHub, without your name or address.';

/// The address of a form in `.github/ISSUE_TEMPLATE`, with what the app knows filled in: the
/// names are those of its fields. The form has the label, since only members may give one here.
String reportAddress({required bool problem, String? system}) =>
    Uri.parse('$appSource/issues/new').replace(
      queryParameters: {
        'template': problem ? 'bug.yml' : 'feature.yml',
        'version': fullVersion(),
        if (problem) 'system': system ?? systemName(),
      },
    ).toString();

/// What the app runs on. A browser only says which system it is for.
String systemName() => kIsWeb
    ? 'A browser on ${defaultTargetPlatform.name}'
    : '${Platform.operatingSystem} ${Platform.operatingSystemVersion}';

/// An email to write, with the questions of the forms. Those who read it know its subject by
/// how it begins.
String reportMail({required bool problem, String? system}) {
  final subject = problem ? 'Nightingale problem: ' : 'Nightingale request: ';
  final questions = problem
      ? ['What happened?', 'How can we make it happen?']
      : ['What are you trying to do?', 'How could it work?'];
  final body = [
    reportNotice,
    for (final q in questions) '# $q\r\n\r\n',
    'Version: ${fullVersion()}${problem ? '\r\nSystem: ${system ?? systemName()}' : ''}',
  ].join('\r\n\r\n');
  // Not `queryParameters`, which has plus signs for spaces. Mail programs show those.
  return 'mailto:$reportEmail?subject=${Uri.encodeComponent(subject)}'
      '&body=${Uri.encodeComponent(body)}';
}

Future<void> showReport(BuildContext context, {required bool problem}) =>
    showDialog<void>(
      context: context,
      builder: (_) => ReportBox(problem: problem),
    );

/// Says what a report is, before the form. Its button is also needed for Safari, which lets a
/// page open a tab only while it handles a click: a menu runs its command a frame later.
class ReportBox extends StatelessWidget {
  final bool problem;

  /// Shows a web page, or an email in the program for that.
  final Future<void> Function(String address) open;

  const ReportBox({super.key, required this.problem, this.open = openInViewer});

  @override
  Widget build(BuildContext context) {
    void show(String address) {
      open(address);
      Navigator.pop(context);
    }

    void onGitHub() => show(reportAddress(problem: problem));

    return DialogKeys(
      onOk: onGitHub,
      child: AlertDialog(
        title: Text(problem ? 'Report a Problem' : 'Request a Feature'),
        content: SizedBox(
          width: 400,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  problem
                      ? 'Something is wrong or missing? Tell us what you did and what happened. '
                            'Pictures help.'
                      : 'Tell us what you would like to do, and how it could work.',
                ),
                const SizedBox(height: 12),
                const Text(
                  'With a GitHub account, use the form there. Without one, write an email. It is '
                  'posted there without your name or address, and files that you attach go only '
                  'to the people who work on Nightingale. Either way, what you write is public.',
                ),
                const SizedBox(height: 12),
                const Text('If no email opens, write to this address:'),
                Row(
                  children: [
                    const SelectableText(reportEmail),
                    const SizedBox(width: 8),
                    TextButton(
                      onPressed: () => Clipboard.setData(
                        const ClipboardData(text: reportEmail),
                      ),
                      child: const Text('Copy'),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
          ),
          TextButton(
            onPressed: () => show(reportMail(problem: problem)),
            child: const Text('Write an Email'),
          ),
          FilledButton(
            autofocus: true,
            onPressed: onGitHub,
            child: const Text('Open GitHub'),
          ),
        ],
      ),
    );
  }
}
