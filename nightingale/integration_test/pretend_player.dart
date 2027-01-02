// In place of the page in the user's browser that plays a recording: see lib/player_page.dart.

import 'dart:async';
import 'dart:convert';
import 'dart:io';

class PretendPlayer {
  String address = '';
  double at = 0;
  bool plays = false;
  int speed = 100;
  String problem = '';

  /// How many times it was told to go somewhere
  int sought = 0;

  WebSocket? _app;
  Timer? _clock;

  /// What the browser does with the page's address, and then the user, who lets it play
  Future<void> open(String url) async {
    await close();
    final app = await WebSocket.connect(
      '${url.replaceFirst('http', 'ws')}socket',
      headers: {'origin': Uri.parse(url).origin},
    );
    _app = app;
    app
      ..listen((message) => _told(jsonDecode(message as String) as Map<String, Object?>))
      ..add('{"ready":true}');
    const often = Duration(milliseconds: 50);
    _clock = Timer.periodic(often, (_) {
      if (plays) at += often.inMilliseconds * speed / 100;
      final now = {'at': at, 'plays': plays, 'speed': speed, 'problem': problem};
      if (app.readyState == WebSocket.open) app.add(jsonEncode(now));
    });
  }

  void _told(Map<String, Object?> what) {
    switch (what['do']) {
      case 'show':
        address = what['address']! as String;
      case 'play':
        plays = true;
      case 'pause':
        plays = false;
      case 'seek':
        at = (what['ms']! as num).toDouble();
        sought++;
      case 'speed':
        speed = what['percent']! as int;
    }
  }

  Future<void> close() async {
    _clock?.cancel();
    await _app?.close();
    _app = null;
  }
}
