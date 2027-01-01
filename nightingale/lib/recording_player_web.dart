import 'dart:js_interop';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';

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

const bool canPlayRecordings = true;

/// The player for an address. There can be one at a time.
Widget recordingPlayer(String address) => HtmlElementView.fromTagName(
  key: ValueKey(address),
  tagName: 'div',
  onElementCreated: (element) => _show(element as JSObject, address),
);

void playRecording() => _play();

void pauseRecording() => _pause();

void seekRecording(double ms) => _seek(ms);

void closeRecordingPlayer() => _close();

/// In milliseconds
double recordingPosition() => _position();

bool isRecordingPlaying() => _isPlaying();

/// What went wrong, or empty
String recordingProblem() => _problem();

void clickForBarline() => _click();

/// The sound of a file, 22,050 samples a second
Future<Float32List> samplesOf(Uint8List file) async =>
    (await _samples(file.toJS).toDart).toDart;
