// Help > Report a Problem and Request a Feature: forms for a new issue on GitHub. The original
// has nothing like it.

import 'dart:io' show Platform;

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import 'about.dart' show appVersion, appSource;
import 'dialog_keys.dart';
import 'file_dialogs.dart' show openInViewer;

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

Future<void> showReport(BuildContext context, {required bool problem}) =>
    showDialog<void>(
      context: context,
      builder: (_) => ReportBox(problem: problem),
    );

/// Says what a report is, before the form. Its button is also needed for Safari, which lets a
/// page open a tab only while it handles a click: a menu runs its command a frame later.
class ReportBox extends StatelessWidget {
  final bool problem;

  /// Shows a web page.
  final Future<void> Function(String address) open;

  const ReportBox({super.key, required this.problem, this.open = openInViewer});

  @override
  Widget build(BuildContext context) {
    void onGitHub() {
      open(reportAddress(problem: problem));
      Navigator.pop(context);
    }

    return DialogKeys(
      onOk: onGitHub,
      child: AlertDialog(
        title: Text(problem ? 'Report a Problem' : 'Request a Feature'),
        content: SizedBox(
          width: 400,
          child: Text(
            '${problem ? 'Something is wrong or missing? Tell us what you did and what happened. '
                      'Pictures help.' : 'Tell us what you would like to do, and how it could work.'}'
            '\n\nThis is a form on GitHub, for which you need an account there. What you write is '
            'public.',
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: const Text('Cancel'),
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
