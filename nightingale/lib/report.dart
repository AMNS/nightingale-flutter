// Help > Report a Problem and Request a Feature: forms for a new issue on GitHub. The original
// has nothing like it.

import 'dart:io' show Platform;

import 'package:flutter/foundation.dart';

import 'about.dart' show appVersion, appSource;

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
