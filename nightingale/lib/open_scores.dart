import 'dart:async' show Timer;

import 'package:material_ui/material_ui.dart';

import 'score_editor.dart';
import 'src/rust/api/editor.dart';

/// A score that is open. Its music is in Rust, under the same number.
class OpenScore {
  final int id;
  final EditorPagesDto pages;
  String title;

  /// The file it is from, or null.
  String? path;

  /// Whether it was opened so that it can only be saved as another file.
  bool readOnly;

  /// The Notelist file it was made from. Saving asks for a new file, as in OG.
  final String? notelist;

  /// Which of the bundled scores it is, or -1.
  int sample;

  bool unsaved = false;

  /// Until it is kept in the browser with its changes
  Timer? draft;

  /// Screen pixels per point
  double zoom;

  /// Where it is scrolled to
  final ScorePlace place = ScorePlace();

  final GlobalKey<ScoreEditorState> editor = GlobalKey();

  OpenScore({
    required this.id,
    required this.pages,
    required this.title,
    required this.zoom,
    this.path,
    this.readOnly = false,
    this.notelist,
    this.sample = -1,
  });
}

/// The scores that are open, to choose the one in front. OG has a window for each.
class ScoreTabs extends StatelessWidget {
  final List<OpenScore> scores;
  final OpenScore? front;
  final ValueChanged<OpenScore> onChosen;
  final ValueChanged<OpenScore> onClosed;

  const ScoreTabs({
    super.key,
    required this.scores,
    required this.front,
    required this.onChosen,
    required this.onClosed,
  });

  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    return Container(
      height: 34,
      color: colors.surfaceContainerLow,
      child: ListView(
        scrollDirection: Axis.horizontal,
        children: [
          for (final score in scores)
            InkWell(
              key: ValueKey('tab-${score.id}'),
              onTap: () => onChosen(score),
              child: Container(
                padding: const EdgeInsets.only(left: 12, right: 4),
                decoration: BoxDecoration(
                  color: score == front ? colors.primaryContainer : null,
                  border: Border(
                    right: BorderSide(color: colors.outlineVariant),
                  ),
                ),
                child: Row(
                  children: [
                    Text(
                      score.unsaved ? '${score.title} •' : score.title,
                      style: const TextStyle(fontSize: 12),
                    ),
                    IconButton(
                      tooltip: 'Close',
                      iconSize: 14,
                      visualDensity: VisualDensity.compact,
                      icon: const Icon(Icons.close),
                      onPressed: () => onClosed(score),
                    ),
                  ],
                ),
              ),
            ),
        ],
      ),
    );
  }
}
