import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/services.dart' show rootBundle;
import 'package:material_ui/material_ui.dart';

import 'app_window.dart';
import 'player_page.dart';
import 'src/rust/api/editor.dart';

// As in recording_player_web.dart, but the player is on a page that the user's browser shows, as a window of its
// own where it can.

/// The page, while it is being made too. There can be one at a time.
Future<PlayerPage>? _making;
PlayerPage? _page;
String _address = '';
String _problem = '';
int _speed = 100;

/// The player for an address. There can be one at a time.
Widget recordingPlayer(String address) =>
    _PlayerPanel(key: ValueKey(address), address: address);

void playRecording() => _page?.play();

void pauseRecording() => _page?.pause();

void seekRecording(double ms) => _page?.seek(ms);

/// In percent. SoundCloud's player has only one.
void setRecordingSpeed(int percent) {
  _speed = percent;
  _page?.setSpeed(percent);
}

void closeRecordingPlayer() {
  final making = _making;
  _making = null;
  _page = null;
  _address = '';
  _problem = '';
  if (making != null) unawaited(making.then((p) => p.close(), onError: (_) {}));
}

/// In milliseconds
double recordingPosition() => _page?.position ?? 0;

bool isRecordingPlaying() => _page?.isPlaying ?? false;

/// What went wrong, or empty
String recordingProblem() => _page?.problem ?? _problem;

void clickForBarline() => _page?.click();

/// Find the barlines of the recording in its sound, from a file.
Future<RecordingDto> findBarlinesIn(Uint8List file) => recordingFindInFile(file: file);

Future<void> _show(String address) async {
  try {
    if (_address != address || _making == null) {
      closeRecordingPlayer();
      _address = address;
      final script = await rootBundle.loadString('web/recording.js');
      // It can have been closed since.
      if (_address != address) return;
      final making = _making ??= PlayerPage.begin(address, script);
      final page = await making;
      if (_making != making) return;
      _page = page..setSpeed(_speed);
    }
    final page = await _making;
    if (page != null && page.state.value == PlayerPageState.closed) {
      await openInWindow(page.url);
    }
  } catch (e) {
    debugPrint('[Nightingale] No player: $e');
    _making = null;
    _problem = 'The player can’t be opened. It needs a browser.';
  }
}

/// Says how it is with the page.
class _PlayerPanel extends StatefulWidget {
  final String address;

  const _PlayerPanel({super.key, required this.address});

  @override
  State<_PlayerPanel> createState() => _PlayerPanelState();
}

class _PlayerPanelState extends State<_PlayerPanel> {
  @override
  void initState() {
    super.initState();
    // Not again if it only moves, when the window gets narrower
    if (_address != widget.address) unawaited(_open());
  }

  Future<void> _open() async {
    await _show(widget.address);
    if (mounted) setState(() {});
  }

  Widget _says(PlayerPageState state) => Column(
    mainAxisAlignment: MainAxisAlignment.center,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(switch (state) {
        PlayerPageState.closed => 'The recording is played in a window of its own, or in your browser.',
        PlayerPageState.open => 'In the player’s window, click “Let Nightingale play”. Then come back here.',
        PlayerPageState.ready => 'It plays in the player’s window. Leave that open.',
      }),
      if (state == PlayerPageState.closed)
        TextButton(onPressed: _open, child: const Text('Open the Player')),
    ],
  );

  @override
  Widget build(BuildContext context) {
    final page = _page;
    if (page == null) return _says(PlayerPageState.closed);
    return ValueListenableBuilder(
      valueListenable: page.state,
      builder: (context, state, child) => _says(state),
    );
  }
}
