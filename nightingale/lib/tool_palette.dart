import 'package:material_ui/material_ui.dart';

import 'src/rust/api/editor.dart';

/// Code of the arrow tool, which selects.
const int arrowTool = 3;

/// Codes of the tie and slur tool, and of the one that moves notes.
const int slurTool = 0x60;
const int dragTool = 0x6a;

/// Codes of the one that selects what it is dragged over, and of those for MIDI patches and
/// pan settings.
const int threaderTool = 0x64;
const int patchTool = 0x7A;
const int panTool = 0x7C;

/// Code of the one that makes space where it is dragged.
const int spaceTool = 0x4F;

/// Codes of the hairpin tools, and of the one that asks how many slashes.
const int crescendoTool = 0x3C;
const Set<int> hairpinTools = {crescendoTool, 0x3E};
const int tremoloTool = 0x2F;

/// Codes of the tools for notes, from a breve to a 128th.
const List<int> noteTools = [
  0xDD, 0x77, 0x68, 0x71, 0x65, //
  0x78, 0x72, 0x74, 0x79,
];

/// Codes of the tools for the modifiers in the original's dialog, in its order.
const List<int> modifierTools = [
  0x3B, 0xB7, 0x27, 0x2D, 0x5E, 0xDF, // staccato to heavy accent and staccato
  0x55, 0x75, 0x6D, 0xB5, 0xA3, 0xA0, // fermata to turn
  0x30, 0x31, 0x32, 0x33, 0x34, 0x35, // fingerings
  0x56, 0x44, 0x6F, 0x2B, // up bow to plus
];

/// The tool palette, drawn with the original's bitmap.
class ToolPalette extends StatelessWidget {
  final List<ToolDto> tools;
  final int selected;
  final ValueChanged<ToolDto> onSelected;

  const ToolPalette({
    super.key,
    required this.tools,
    required this.selected,
    required this.onSelected,
  });

  // Cells in tool_palette.png, including the line on their right and below.
  static const double _cellWidth = 17;
  static const double _cellHeight = 25;
  static const double _imageWidth = 135;
  static const double _imageHeight = 299;
  static const double _scale = 1.5;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: _imageWidth * _scale,
      height: _imageHeight * _scale,
      child: Stack(
        children: [
          Image.asset(
            'assets/tool_palette.png',
            width: _imageWidth * _scale,
            height: _imageHeight * _scale,
            fit: BoxFit.fill,
            filterQuality: FilterQuality.none,
          ),
          for (final tool in tools) _cell(tool),
        ],
      ),
    );
  }

  Widget _cell(ToolDto tool) {
    BoxDecoration? decoration;
    if (tool.code == selected) {
      // Invert it, as the original does.
      decoration = const BoxDecoration(
        color: Colors.white,
        backgroundBlendMode: BlendMode.difference,
      );
    } else if (!tool.ready) {
      decoration = BoxDecoration(color: Colors.white.withValues(alpha: 0.7));
    }
    return Positioned(
      left: tool.column * _cellWidth * _scale,
      top: tool.row * _cellHeight * _scale,
      width: (_cellWidth - 1) * _scale,
      height: (_cellHeight - 1) * _scale,
      child: Tooltip(
        message: tool.ready ? tool.name : '${tool.name} (not ready yet)',
        waitDuration: const Duration(milliseconds: 500),
        child: GestureDetector(
          key: ValueKey('tool-${tool.code}'),
          behavior: HitTestBehavior.opaque,
          onTap: tool.ready ? () => onSelected(tool) : null,
          child: DecoratedBox(decoration: decoration ?? const BoxDecoration()),
        ),
      ),
    );
  }
}

/// The picture of one tool, from the palette.
class ToolPicture extends StatelessWidget {
  final ToolDto tool;
  final bool selected;
  final VoidCallback onTap;

  const ToolPicture({
    super.key,
    required this.tool,
    required this.selected,
    required this.onTap,
  });

  static const double _scale = 2;
  static const double _width = (ToolPalette._cellWidth - 1) * _scale;
  static const double _height = (ToolPalette._cellHeight - 1) * _scale;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tool.name,
      child: GestureDetector(
        behavior: HitTestBehavior.opaque,
        onTap: onTap,
        child: Container(
          width: _width,
          height: _height,
          clipBehavior: Clip.hardEdge,
          decoration: const BoxDecoration(),
          foregroundDecoration: selected
              ? const BoxDecoration(
                  color: Colors.white,
                  backgroundBlendMode: BlendMode.difference,
                )
              : null,
          child: Stack(
            clipBehavior: Clip.hardEdge,
            children: [
              Positioned(
                left: -tool.column * ToolPalette._cellWidth * _scale,
                top: -tool.row * ToolPalette._cellHeight * _scale,
                width: ToolPalette._imageWidth * _scale,
                height: ToolPalette._imageHeight * _scale,
                child: Image.asset(
                  'assets/tool_palette.png',
                  fit: BoxFit.fill,
                  filterQuality: FilterQuality.none,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
