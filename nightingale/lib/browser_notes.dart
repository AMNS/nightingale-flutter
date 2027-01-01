// What is different in a browser: Help > Nightingale in a Browser. The original has nothing
// like it.

import 'package:material_ui/material_ui.dart';

import 'src/rust/api/files.dart';
import 'system.dart';

/// What there is to say, for a browser with or without Web MIDI, in a tab or a window of its
/// own.
List<(String, String)> browserNotes({
  required bool midi,
  required bool tab,
  required bool command,
}) {
  final key = command ? 'Command' : 'Ctrl';
  return [
    (
      'Your scores',
      'Scores stay on this device: nothing is uploaded. Saving, exporting, extracting parts '
          'and printing download a new file each time. The one that you opened stays as it '
          'was. Changes that you don’t save are lost when the page is closed.',
    ),
    if (tab)
      (
        'Shortcuts',
        'The browser keeps $key-N, $key-T and $key-W for itself, so use the menu for those '
            'commands. If you install Nightingale from the browser’s own menu, it has a window '
            'to itself. In Chrome and Edge the shortcuts then work too.',
      ),
    (
      'MIDI keyboards',
      midi
          ? 'You can record from a MIDI keyboard. The browser asks first whether this page may '
                'use it.'
          : 'This browser can’t use them. Chrome, Edge and Firefox can, on a computer.',
    ),
    (
      'Recordings',
      'Play/Rec > Play with Recording… plays one from SoundCloud, YouTube, Vimeo or another '
          'address along with a score. That site then knows that you listen, as if you were '
          'there. Nothing of the score is sent to it.',
    ),
    (
      'Search in Files',
      'A page can’t look through your folders, so this is only in the application.',
    ),
  ];
}

Future<void> showBrowserNotes(BuildContext context) {
  final notes = browserNotes(
    midi: hasMidi(),
    tab: isInTab(),
    command: usesCommandKey,
  );
  final heading = Theme.of(context).textTheme.titleSmall;
  return showDialog<void>(
    context: context,
    builder: (context) => AlertDialog(
      title: const Text('Nightingale in a Browser'),
      content: SizedBox(
        width: 440,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (final (title, text) in notes) ...[
                Text(title, style: heading),
                const SizedBox(height: 4),
                Text(text),
                const SizedBox(height: 12),
              ],
            ],
          ),
        ),
      ),
      actions: [
        TextButton(
          autofocus: true,
          onPressed: () => Navigator.of(context).pop(),
          child: const Text('OK'),
        ),
      ],
    ),
  );
}
