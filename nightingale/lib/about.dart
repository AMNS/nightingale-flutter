// The original's About box: `DoAboutBox` in About.cp. What it says about others' work is at
// the button that was for registering.

import 'package:flutter/foundation.dart';
import 'package:flutter/scheduler.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';

import 'dialog_keys.dart';
import 'file_dialogs.dart' show openInViewer;

/// As in pubspec.yaml, which a test checks.
const appVersion = '0.9.0-alpha';

/// The commit that this was built from, if the build said so: see `scripts/commit.sh`.
const appCommit = String.fromEnvironment('COMMIT');

/// Both, such as 0.9.0-alpha (1a2b3c4)
String fullVersion([String commit = appCommit]) =>
    commit.isEmpty ? appVersion : '$appVersion ($commit)';

const _copyright =
    'Copyright © 1993–2027 Avian Music Notation Foundation.\n'
    'Under the Mozilla Public License, version 2.0';

const appSource = 'https://github.com/AMNS/nightingale-flutter';
const _original = 'https://github.com/AMNS/Nightingale';

/// Where the code of a commit is. One that isn't there has only changes of one's own.
String sourceOf(String commit) =>
    commit.isEmpty ? appSource : '$appSource/tree/${commit.split('-').first}';

/// What the app has besides Flutter's packages, whose licenses Flutter collects itself.
const _licenses = {
  'Briard (music font)': 'assets/fonts/LICENSE-Briard.txt',
  'Bravura (music font)': 'assets/fonts/OFL.txt',
  'Liberation (text fonts)': 'assets/fonts/LICENSE-Liberation.txt',
  'FluidR3Mono GM (sounds)': 'assets/sounds/LICENSE-FluidR3Mono.txt',
};

/// Names and text, in the form of Flutter's own list. `make licenses` makes the file.
Iterable<LicenseEntry> parseLicenses(String all) sync* {
  for (final part in all.split('${'-' * 80}\n').skip(1)) {
    final end = part.indexOf('\n\n');
    yield LicenseEntryWithLineBreaks(
      part.substring(0, end).split('\n').toSet().toList(),
      part.substring(end + 2).trim(),
    );
  }
}

/// Have the licenses of all that isn't a package of Flutter in its list.
void registerLicenses() {
  LicenseRegistry.addLicense(() async* {
    for (final MapEntry(key: name, value: file) in _licenses.entries) {
      final text = await rootBundle.loadString(file);
      yield LicenseEntryWithLineBreaks([name], text);
    }
    final rust = await rootBundle.loadString('assets/licenses/rust.txt');
    yield* Stream.fromIterable(parseLicenses(rust));
  });
}

/// A line of the credits
typedef Credit = ({String text, bool bold, bool pauses});

/// Who made this version, then the original's credits as they are in its resources (`TEXT`
/// 451): π to pause at a line, then ∫ for a bold one. See `SetupCredits`.
List<Credit> parseCredits(String all) => [
  // As there, only what a line's end comes after
  for (var line in all.split('\n')..removeLast())
    () {
      final pauses = line.startsWith('π');
      if (pauses) line = line.substring(1);
      final bold = line.startsWith('∫');
      if (bold) line = line.substring(1);
      return (text: line, bold: bold, pauses: pauses);
    }(),
];

Future<void> showAbout(BuildContext context) async {
  final credits = parseCredits(await rootBundle.loadString('assets/credits.txt'));
  if (!context.mounted) return;
  await showDialog<void>(
    context: context,
    builder: (context) => AboutBox(credits: credits),
  );
}

class AboutBox extends StatelessWidget {
  final List<Credit> credits;

  /// Shows a web page.
  final Future<void> Function(String url) open;

  const AboutBox({
    super.key,
    required this.credits,
    this.open = openInViewer,
  });

  Widget _link(String text, String url) => Tooltip(
    message: url,
    child: TextButton(onPressed: () => open(url), child: Text(text)),
  );

  @override
  Widget build(BuildContext context) {
    void close() => Navigator.pop(context);
    final small = Theme.of(context).textTheme.bodySmall;
    return DialogKeys(
      onOk: close,
      child: AlertDialog(
        content: SizedBox(
          width: 360,
          child: SingleChildScrollView(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                // The picture has a white background.
                ColoredBox(
                  color: Colors.white,
                  child: Image.asset(
                    'assets/about.png',
                    width: 300,
                    semanticLabel: 'Nightingale',
                  ),
                ),
                const SizedBox(height: 8),
                Text('v. ${fullVersion()}', style: small),
                Text(_copyright, style: small, textAlign: TextAlign.center),
                const SizedBox(height: 8),
                Credits(credits),
                Wrap(
                  alignment: WrapAlignment.center,
                  children: [
                    _link('This version on GitHub', sourceOf(appCommit)),
                    _link('The original on GitHub', _original),
                  ],
                ),
                Text(
                  'HINT: To drag symbols, use the hollow arrow tool or hold down the '
                  'option key. To add or change accidentals on notes, use the shift key.',
                  style: small,
                ),
              ],
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => showLicensePage(
              context: context,
              applicationName: 'Nightingale',
              applicationVersion: fullVersion(),
              applicationLegalese: '$_copyright\nSource code: $appSource',
            ),
            child: const Text('Licenses…'),
          ),
          FilledButton(
            autofocus: true,
            onPressed: close,
            child: const Text('OK'),
          ),
        ],
      ),
    );
  }
}

/// The names going by: `AnimateCredits`
class Credits extends StatefulWidget {
  final List<Credit> credits;

  const Credits(this.credits, {super.key});

  /// `CR_LEADING`
  static const leading = 14.0;

  /// `SCROLL_NORM_DELAY`, 4 ticks, for each pixel
  static const step = Duration(microseconds: 4 * 1000000 ~/ 60);

  /// `SCROLL_PAUSE_DELAY`, 90 ticks
  static const pause = Duration(milliseconds: 1500);

  @override
  State<Credits> createState() => _CreditsState();
}

class _CreditsState extends State<Credits> with SingleTickerProviderStateMixin {
  final _scroll = ScrollController();
  late final Ticker _ticker = createTicker(_onTick);
  Duration _last = Duration.zero;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    // Without movement, they can still be scrolled.
    final still = MediaQuery.disableAnimationsOf(context);
    if (still && _ticker.isActive) _ticker.stop();
    if (!still && !_ticker.isActive) {
      _last = Duration.zero;
      _ticker.start();
    }
  }

  @override
  void dispose() {
    _ticker.dispose();
    _scroll.dispose();
    super.dispose();
  }

  void _onTick(Duration now) {
    if (!_scroll.hasClients) return;
    final at = _scroll.offset.round();
    final line = at ~/ Credits.leading;
    final pauses =
        at % Credits.leading == 0 &&
        line < widget.credits.length &&
        widget.credits[line].pauses;
    if (now - _last < (pauses ? Credits.pause : Credits.step)) return;
    _last = now;
    // After the last ones, from the top again
    final next = at + 1;
    _scroll.jumpTo(next > _scroll.position.maxScrollExtent ? 0 : next.toDouble());
  }

  @override
  Widget build(BuildContext context) => SizedBox(
    width: 212,
    height: 88,
    child: ListView(
      controller: _scroll,
      itemExtent: Credits.leading,
      children: [
        for (final c in widget.credits)
          Text(
            c.text,
            textAlign: TextAlign.center,
            maxLines: 1,
            style: TextStyle(
              fontSize: 10,
              height: 1.2,
              fontWeight: c.bold ? FontWeight.bold : FontWeight.normal,
            ),
          ),
      ],
    ),
  );
}
