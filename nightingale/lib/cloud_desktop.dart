import 'dart:typed_data';

import 'cloud.dart';

// As in cloud_web.dart

List<Cloud> clouds() => const [];

bool isInCloud(String path) => false;

Future<String?> writeToCloud(String path, Uint8List data) async => null;
