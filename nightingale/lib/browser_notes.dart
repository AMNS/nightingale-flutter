// What is different in a browser: Help > Nightingale in a Browser. The original has nothing
// like it.

import 'package:material_ui/material_ui.dart';

import 'cloud.dart';
import 'src/rust/api/files.dart';
import 'system.dart';

/// What there is to say, for a browser with or without Web MIDI, in a tab or a window of its
/// own.
List<(String, String)> browserNotes({
  required bool midi,
  required bool tab,
  required bool command,
  bool clouds = false,
}) {
  final key = command ? 'Command' : 'Ctrl';
  return [
    (
      'Your scores',
      'Scores stay on this device: nothing is uploaded${clouds ? ', unless you save to a cloud of yours' : ''}. You can keep them in this browser, and '
          'File > Open… has them then, or save them as files. Chrome and Edge can save to the '
          'file that you opened. In other browsers a file is downloaded each time, as are '
          'exports and extracted parts.',
    ),
    if (clouds)
      (
        'Dropbox and Google Drive',
        'File > Open… and Save As… can use them after you sign in. Your browser talks to them itself, '
            'so your scores never come to us. Nightingale only sees its own folder in Dropbox, and in '
            'Google Drive only files that it made or that you chose. If a score was changed elsewhere '
            'meanwhile, yours is saved beside it.',
      ),
    (
      'If something goes wrong',
      'Changes that you haven’t saved are kept in this browser, and it offers them when you '
          'come back. What a browser keeps is gone if you clear its data, and Safari deletes it '
          'if you use Safari for a week without coming here. So save a file of what matters.',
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
    clouds: clouds().isNotEmpty,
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
