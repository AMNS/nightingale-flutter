import 'dart:js_interop';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';

import 'src/rust/api/editor.dart';

// What web/recording.js has

@JS('nightingaleRecording.show')
external JSPromise<JSAny?> _show(JSObject element, String address);

@JS('nightingaleRecording.close')
external void _close();

@JS('nightingaleRecording.play')
external void _play();

@JS('nightingaleRecording.pause')
external void _pause();

@JS('nightingaleRecording.seek')
external void _seek(double ms);

@JS('nightingaleRecording.setSpeed')
external void _setSpeed(int percent);

@JS('nightingaleRecording.speed')
external int _speed();

@JS('nightingaleRecording.position')
external double _position();

@JS('nightingaleRecording.isPlaying')
external bool _isPlaying();

@JS('nightingaleRecording.problem')
external String _problem();

@JS('nightingaleRecording.click')
external void _click();

@JS('nightingaleRecording.samples')
external JSPromise<JSFloat32Array> _samples(JSUint8Array file);

/// The player for an address. There can be one at a time.
Widget recordingPlayer(String address) => HtmlElementView.fromTagName(
  key: ValueKey(address),
  tagName: 'div',
  onElementCreated: (element) => _show(element as JSObject, address),
);

void playRecording() => _play();

void pauseRecording() => _pause();

void seekRecording(double ms) => _seek(ms);

/// In percent. SoundCloud's player has only one.
void setRecordingSpeed(int percent) => _setSpeed(percent);

/// What it really plays at
int recordingSpeed() => _speed();

void closeRecordingPlayer() => _close();

/// In milliseconds
double recordingPosition() => _position();

bool isRecordingPlaying() => _isPlaying();

/// What went wrong, or empty
String recordingProblem() => _problem();

void clickForBarline() => _click();

/// Find the barlines of the recording in its sound, from a file.
Future<RecordingDto> findBarlinesIn(Uint8List file) async {
  final sound = (await _samples(file.toJS).toDart).toDart;
  // Let it say so first, since nothing is drawn meanwhile.
  await WidgetsBinding.instance.endOfFrame;
  return recordingFind(sound: sound, rate: 22050);
}
