// The palette widget, with tools made up here. No Rust bridge calls.

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/src/rust/api/editor.dart';
import 'package:nightingale/tool_palette.dart';

void main() {
  const quarter = ToolDto(
    code: 0x71, name: 'Quarter note', row: 3, column: 0, pictureRow: 3, pictureColumn: 0, ready: true,
    cursorCell: 3, hotX: 6, hotY: 14);
  const clef = ToolDto(
    code: 0x26, name: 'Treble clef', row: 3, column: 4, pictureRow: 3, pictureColumn: 4, ready: false,
    cursorCell: 13, hotX: 8, hotY: 8);

  testWidgets('a tap picks a tool, unless it is not ready', (tester) async {
    final picked = <int>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ToolPalette(
            tools: const [quarter, clef],
            selected: arrowTool,
            onSelected: (tool) => picked.add(tool.code),
          ),
        ),
      ),
    );
    await tester.tap(find.byKey(const ValueKey('tool-${0x71}')));
    await tester.tap(find.byKey(const ValueKey('tool-${0x26}')));
    expect(picked, [0x71]);
  });

  testWidgets('dragging with the Option key swaps two tools', (tester) async {
    final swapped = <(int, int)>[];
    final picked = <int>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ToolPalette(
            tools: const [quarter, clef],
            selected: arrowTool,
            onSelected: (tool) => picked.add(tool.code),
            onSwapped: (one, other) => swapped.add((one, other)),
          ),
        ),
      ),
    );
    await tester.sendKeyDownEvent(LogicalKeyboardKey.altLeft);
    final from = tester.getCenter(find.byKey(const ValueKey('tool-${0x71}')));
    final to = tester.getCenter(find.byKey(const ValueKey('tool-${0x26}')));
    final mouse = await tester.startGesture(from);
    await mouse.moveTo(to);
    await mouse.up();
    await tester.sendKeyUpEvent(LogicalKeyboardKey.altLeft);
    expect(swapped, [(24, 28)]);
    expect(picked, isEmpty);
  });

  testWidgets('the corner changes how much is shown', (tester) async {
    final sizes = <(int, int)>[];
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ToolPalette(
            tools: const [quarter, clef],
            selected: arrowTool,
            onSelected: (_) {},
            onResized: (across, down) => sizes.add((across, down)),
          ),
        ),
      ),
    );
    await tester.drag(
      find.byKey(const ValueKey('palette-corner')),
      const Offset(-100, -200),
    );
    expect(sizes, hasLength(1));
    expect(sizes.single.$1, lessThan(ToolPalette.maxAcross));
    expect(sizes.single.$2, lessThan(ToolPalette.maxDown));
  });
}
