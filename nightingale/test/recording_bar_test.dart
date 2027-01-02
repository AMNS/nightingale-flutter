// The bar for playing along with a recording. No Rust bridge calls.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/recording_bar.dart';
import 'package:nightingale/src/rust/api/editor.dart';
import 'package:nightingale/together.dart';

void main() {
  BarlineDto bar(int measure, double at, {int time = 1, bool unsure = false}) =>
      BarlineDto(bar: measure - 1, measure: measure, time: time, at: at, unsure: unsure);

  final barlines = [
    bar(1, 1200),
    bar(2, 6310),
    bar(2, 9000, time: 2, unsure: true),
    bar(3, -1),
  ];

  test('times and barlines are named', () {
    expect(timeText(61239), '1:01.24');
    expect(timeText(59996), '1:00.00');
    expect(timeText(-1), '–');
    expect(barlineAt(barlines, 1000), -1);
    expect(barlineAt(barlines, 6310), 1);
    expect(barlineAt(barlines, 99999), 2);
    expect(barlineName(barlines, -1), 'Before the first barline');
    expect(barlineName(barlines, 1), 'Measure 2 of 2');
    expect(barlineName(barlines, 2), 'Measure 2 of 2, time 2');
    expect(barlineName(barlines, 3), 'The end');
  });

  for (final width in [500.0, 1200.0]) {
    testWidgets('barlines are chosen, tapped and moved, $width wide', (tester) async {
      tester.view.physicalSize = Size(width, 900);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.reset);
      final done = <String>[];
      Widget bar({required int chosen, required bool playing, Hears hears = Hears.recording}) => MaterialApp(
        home: Scaffold(
          body: RecordingBar(
            recording: RecordingDto(
              address: 'https://soundcloud.com/chirgwin/bridal-march',
              barlines: barlines,
              played: const [],
              hasRepeats: true,
              withoutRepeats: false,
              unsaved: false,
              alert: '',
            ),
            player: const Placeholder(),
            chosen: chosen,
            playing: playing,
            hears: hears,
            speed: 50,
            loops: false,
            clicks: false,
            busy: false,
            onPlay: () => done.add('play'),
            onHears: (what) => done.add('hears ${what.name}'),
            onSpeed: () => done.add('speed'),
            onLoops: (on) => done.add('loops $on'),
            onTap: () => done.add('tap'),
            onChosen: (i) => done.add('chosen $i'),
            onNudge: (by) => done.add('nudge $by'),
            onClicks: (on) => done.add('clicks $on'),
            onWithoutRepeats: (on) => done.add('without $on'),
            onFind: () => done.add('find'),
            onChange: () => done.add('change'),
            onRemove: () => done.add('remove'),
            onClose: () => done.add('close'),
          ),
        ),
      );
      await tester.pumpWidget(bar(chosen: 1, playing: true));
      if (width < 600) {
        // There is not much room on a phone, and marking isn't what it is mostly for.
        expect(find.text('Find Barlines…'), findsNothing);
        await tester.tap(find.text('Mark Barlines'));
        await tester.pumpAndSettle();
      }
      expect(find.textContaining('Measure 2 of 2'), findsOneWidget);
      expect(find.textContaining('0:06.31'), findsOneWidget);
      expect(find.text('3 of 4 barlines are marked.'), findsOneWidget);
      for (final what in [
        find.byTooltip('Pause (space bar)'),
        find.text('Both'),
        // Not for SoundCloud
        find.text('Speed 100%'),
        find.text('Loop the selection'),
        find.text('Barline (T)'),
        find.byTooltip('The next barline'),
        find.text('−0.1 s'),
        find.text('Click at barlines'),
        find.text('Without repeats'),
        find.text('Find Barlines…'),
        find.text('Change…'),
        find.text('Remove…'),
        find.text('Close'),
      ]) {
        await tester.tap(what);
      }
      expect(done, [
        'play', 'hears both', 'loops true', 'tap', 'chosen 2', 'nudge -100.0', 'clicks true', 'without true', 'find', 'change', 'remove', 'close', //
      ]);
      // Nothing can be tapped while it is silent, and what isn't marked can't be moved.
      done.clear();
      await tester.pumpWidget(bar(chosen: 3, playing: false));
      await tester.tap(find.text('Barline (T)'));
      await tester.tap(find.text('+0.02'));
      // Nor while it is the instruments that are heard
      await tester.pumpWidget(bar(chosen: 3, playing: true, hears: Hears.instruments));
      await tester.tap(find.text('Barline (T)'));
      expect(done, isEmpty);
      await tester.tap(find.text('Speed 50%'));
      expect(done, ['speed']);
    });
  }

  testWidgets('an address is asked for', (tester) async {
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (c) {
            context = c;
            return const SizedBox();
          },
        ),
      ),
    );
    final result = askRecording(context);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'http://a.b/c');
    await tester.pump();
    await tester.tap(find.text('OK'));
    await tester.pump();
    // Only addresses that begin with https
    expect(find.text('Play with Recording'), findsOneWidget);
    await tester.enterText(find.byType(TextField), ' https://youtu.be/x ');
    await tester.pump();
    await tester.tap(find.text('OK'));
    await tester.pumpAndSettle();
    expect(await result, 'https://youtu.be/x');
  });
}
