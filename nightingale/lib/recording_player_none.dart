import 'dart:typed_data';

import 'package:flutter/widgets.dart';

// As in recording_player_web.dart

const bool canPlayRecordings = false;

Widget recordingPlayer(String address) => const SizedBox();

void playRecording() {}

void pauseRecording() {}

void seekRecording(double ms) {}

void closeRecordingPlayer() {}

double recordingPosition() => 0;

bool isRecordingPlaying() => false;

String recordingProblem() => '';

void clickForBarline() {}

Future<Float32List> samplesOf(Uint8List file) async =>
    throw UnsupportedError('Only in a browser');
