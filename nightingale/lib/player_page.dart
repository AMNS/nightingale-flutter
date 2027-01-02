// For the desktop: a page in the user's browser with the player of a recording. The players of SoundCloud, YouTube
// and Vimeo are web pages, so the app gives the browser one to show them in, and the two talk over a
// WebSocket. Only this computer can reach it, and only with the key in its address.

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';

/// How far the page is
enum PlayerPageState {
  /// It isn't open, or not any more.
  closed,

  /// It is open, but the browser plays nothing until the user has clicked in it.
  open,
  ready,
}

class PlayerPage {
  final HttpServer _server;

  /// What is in web/recording.js
  final String _script;
  final String _key;
  final String address;
  WebSocket? _page;

  final ValueNotifier<PlayerPageState> state = ValueNotifier(PlayerPageState.closed);

  double _at = 0;
  final Stopwatch _since = Stopwatch();
  bool _plays = false;

  /// In percent: what it is asked to play at, and does
  int _wantedSpeed = 100;
  int _speed = 100;
  String _problem = '';

  PlayerPage._(this._server, this._script, this._key, this.address);

  static Future<PlayerPage> begin(String address, String script) async {
    final server = await HttpServer.bind(InternetAddress.loopbackIPv4, 0);
    final random = Random.secure();
    final key = [
      for (var i = 0; i < 16; i++) random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join();
    final page = PlayerPage._(server, script, key, address);
    server.listen(
      (request) => unawaited(page._answer(request)),
      onError: (Object e) => debugPrint('[Nightingale] Player page: $e'),
    );
    return page;
  }

  String get _origin => 'http://localhost:${_server.port}';

  /// For the browser
  String get url => '$_origin/$_key/';

  bool get isPlaying => _plays;

  /// In milliseconds
  double get position =>
      _plays ? _at + _since.elapsedMicroseconds / 1000 * _speed / 100 : _at;

  int get speed => _speed;

  /// What went wrong, or empty
  String get problem => _problem;

  void play() => _tell({'do': 'play'});

  void pause() => _tell({'do': 'pause'});

  void click() => _tell({'do': 'click'});

  void setSpeed(int percent) {
    if (percent == _wantedSpeed) return;
    _wantedSpeed = percent;
    _tellSpeed();
  }

  void _tellSpeed() => _tell({'do': 'speed', 'percent': _wantedSpeed});

  void seek(double ms) {
    final to = max(0.0, ms);
    _isAt(to, _plays);
    _tell({'do': 'seek', 'ms': to});
  }

  Future<void> close() async {
    final page = _page;
    _page = null;
    _gone();
    await page?.close();
    await _server.close(force: true);
  }

  void _tell(Map<String, Object> what) => _page?.add(jsonEncode(what));

  void _isAt(double ms, bool plays) {
    _at = ms;
    _plays = plays;
    _since
      ..reset()
      ..start();
  }

  void _gone() {
    _isAt(position, false);
    state.value = PlayerPageState.closed;
  }

  Future<void> _answer(HttpRequest request) async {
    final response = request.response;
    try {
      // Another site can have a name that leads here, but not this one.
      final isOurs = request.headers.value('host') == 'localhost:${_server.port}';
      final path = request.uri.path;
      if (!isOurs || !path.startsWith('/$_key/')) {
        response.statusCode = HttpStatus.notFound;
        await response.close();
        return;
      }
      switch (path.substring(_key.length + 2)) {
        case '':
          _isText(response, ContentType.html);
          response.write(playerPageHtml);
        case 'recording.js':
          _isText(response, ContentType('text', 'javascript', charset: 'utf-8'));
          response.write(_script);
        case 'socket' when request.headers.value('origin') == _origin:
          _talk(await WebSocketTransformer.upgrade(request));
          return;
        default:
          response.statusCode = HttpStatus.notFound;
      }
      await response.close();
    } catch (e) {
      debugPrint('[Nightingale] Player page: $e');
    }
  }

  void _isText(HttpResponse response, ContentType type) {
    response.headers.contentType = type;
    response.headers.set('cache-control', 'no-store');
  }

  void _talk(WebSocket page) {
    // If it was open already, this one is it now.
    final before = _page;
    _page = page;
    unawaited(before?.close());
    _problem = '';
    _isAt(0, false);
    state.value = PlayerPageState.open;
    page.listen(
      (message) {
        if (_page == page && message is String) _heard(message);
      },
      onDone: () {
        if (_page != page) return;
        _page = null;
        _gone();
      },
      onError: (Object e) => debugPrint('[Nightingale] Player page: $e'),
    );
    _tell({'do': 'show', 'address': address});
    if (_wantedSpeed != 100) _tellSpeed();
  }

  void _heard(String message) {
    final Object? said;
    try {
      said = jsonDecode(message);
    } on FormatException {
      return;
    }
    if (said case {'speed': final num speed}) _speed = speed.round();
    if (said case {'at': final num at, 'plays': final bool plays}) {
      _isAt(at.toDouble(), plays);
    }
    if (said case {'problem': final String problem}) _problem = problem;
    if (said case {'ready': true}) state.value = PlayerPageState.ready;
  }
}

/// Browsers let a page make sound only after a click in it.
const String playerPageHtml = r'''
<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width">
<title>Nightingale: Recording</title>
<style>
  :root { color-scheme: light dark; }
  body { font: 15px system-ui, sans-serif; max-width: 640px; margin: 1em auto; padding: 0 1em; }
  #player { height: 240px; margin-top: 1em; }
  button { font: inherit; padding: 0.6em 1.2em; }
</style>
</head>
<body>
<p id="say">Nightingale plays this recording here, and shows where it is in the score.</p>
<button id="begin">Let Nightingale play</button>
<div id="player"></div>
<script src="recording.js"></script>
<script>
  const [say, begin, player] = ['say', 'begin', 'player'].map((id) => document.getElementById(id));
  const recording = globalThis.nightingaleRecording;
  const socket = new WebSocket(`ws://${location.host}${location.pathname}socket`);
  const tell = (what) => { if (socket.readyState === 1) socket.send(JSON.stringify(what)); };
  let before = '';
  function look() {
    const plays = recording.isPlaying();
    const now = { at: recording.position(), plays, speed: recording.speed(), problem: recording.problem() };
    const text = JSON.stringify(now);
    if (plays || text !== before) tell(now);
    before = text;
  }
  socket.onmessage = (e) => {
    const what = JSON.parse(e.data);
    if (what.do === 'show') recording.show(player, what.address);
    if (what.do === 'play') recording.play();
    if (what.do === 'pause') recording.pause();
    if (what.do === 'seek') recording.seek(what.ms);
    if (what.do === 'speed') recording.setSpeed(what.percent);
    if (what.do === 'click') recording.click();
  };
  socket.onclose = () => {
    recording.close();
    player.replaceChildren();
    begin.remove();
    say.textContent = 'Nightingale is done with this recording. You can close this page.';
    // A window of its own can be closed from here, and a tab stays.
    window.close();
  };
  begin.onclick = () => {
    recording.click();
    tell({ ready: true });
    begin.remove();
    say.textContent = 'Go back to Nightingale to play it. If nothing is heard, press play here once. ' +
      'Leave this page open meanwhile.';
  };
  setInterval(look, 100);
</script>
</body>
</html>
''';
