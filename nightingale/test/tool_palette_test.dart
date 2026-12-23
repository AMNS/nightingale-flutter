// The palette widget, with tools made up here. No Rust bridge calls.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/src/rust/api/editor.dart';
import 'package:nightingale/tool_palette.dart';

void main() {
  const quarter = ToolDto(
    code: 0x71, name: 'Quarter note', row: 3, column: 0, ready: true,
    cursorCell: 3, hotX: 6, hotY: 14);
  const clef = ToolDto(
    code: 0x26, name: 'Treble clef', row: 3, column: 4, ready: false,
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
}
