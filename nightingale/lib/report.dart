// Help > Report a Problem and Request a Feature: forms for a new issue on GitHub, and the same
// by email for those who have no account there. The original has nothing like it.

import 'dart:io' show Platform;

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'about.dart' show appVersion, appSource;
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
        'version': appVersion,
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
    'Version: $appVersion${problem ? '\r\nSystem: ${system ?? systemName()}' : ''}',
  ].join('\r\n\r\n');
  // Not `queryParameters`, which has plus signs for spaces. Mail programs show those.
  return 'mailto:$reportEmail?subject=${Uri.encodeComponent(subject)}'
      '&body=${Uri.encodeComponent(body)}';
}

Future<void> showReportMail(BuildContext context) => showDialog<void>(
  context: context,
  builder: (_) => const ReportMailBox(),
);

class ReportMailBox extends StatelessWidget {
  /// Shows the email in the program for that.
  final Future<void> Function(String address) open;

  const ReportMailBox({super.key, this.open = openInViewer});

  @override
  Widget build(BuildContext context) {
    void write({required bool problem}) {
      Navigator.pop(context);
      open(reportMail(problem: problem));
    }

    return AlertDialog(
      title: const Text('Email a Report'),
      content: SizedBox(
        width: 440,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'You don’t need a GitHub account for this. What you write is posted there for '
              'everyone to read, without your name or address. Files that you attach are not '
              'posted: only the people who work on Nightingale get them.',
            ),
            const SizedBox(height: 12),
            const Text(
              'The buttons below begin an email in your mail program. If nothing opens, write '
              'to this address yourself:',
            ),
            Row(
              children: [
                const SelectableText(reportEmail),
                const SizedBox(width: 8),
                TextButton(
                  onPressed: () =>
                      Clipboard.setData(const ClipboardData(text: reportEmail)),
                  child: const Text('Copy'),
                ),
              ],
            ),
          ],
        ),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        TextButton(
          onPressed: () => write(problem: false),
          child: const Text('Request a Feature'),
        ),
        FilledButton(
          autofocus: true,
          onPressed: () => write(problem: true),
          child: const Text('Report a Problem'),
        ),
      ],
    );
  }
}
