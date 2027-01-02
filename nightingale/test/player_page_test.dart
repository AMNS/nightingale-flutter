// The page in the browser that plays a recording for the desktop app. No Rust bridge calls, and no widgets: those
// tests have no network, not even this computer's own.

import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:nightingale/player_page.dart';

void main() {
  const address = 'https://soundcloud.com/chirgwin/bridal-march';

  Future<void> until(bool Function() isSo) async {
    for (var i = 0; i < 200 && !isSo(); i++) {
      await Future<void>.delayed(const Duration(milliseconds: 10));
    }
    expect(isSo(), isTrue);
  }

  Future<(int, String)> get(String url, {String? host}) async {
    final client = HttpClient();
    final request = await client.getUrl(Uri.parse(url));
    if (host != null) request.headers.set('host', host);
    final response = await request.close();
    final text = await utf8.decodeStream(response);
    client.close();
    return (response.statusCode, text);
  }

  test('only the page itself gets an answer', () async {
    final page = await PlayerPage.begin(address, 'the script');
    addTearDown(page.close);
    expect(await get(page.url), (200, playerPageHtml));
    expect(await get('${page.url}recording.js'), (200, 'the script'));
    final root = Uri.parse(page.url).replace(path: '/').toString();
    expect((await get(root)).$1, 404);
    expect((await get('${page.url}other')).$1, 404);
    expect((await get(page.url, host: 'example.com')).$1, 404);
    final socket = '${page.url.replaceFirst('http', 'ws')}socket';
    await expectLater(
      WebSocket.connect(socket, headers: {'origin': 'https://example.com'}),
      throwsA(isA<WebSocketException>()),
    );
    expect(page.state.value, PlayerPageState.closed);
  });

  test('it is told what to do, and says where it is', () async {
    final page = await PlayerPage.begin(address, '');
    final origin = Uri.parse(page.url).origin;
    final told = <Object?>[];
    final socket = await WebSocket.connect(
      '${page.url.replaceFirst('http', 'ws')}socket',
      headers: {'origin': origin},
    );
    var isClosed = false;
    socket.listen((m) => told.add(jsonDecode(m as String)), onDone: () => isClosed = true);
    await until(() => told.isNotEmpty);
    expect(told, [
      {'do': 'show', 'address': address},
    ]);
    expect(page.state.value, PlayerPageState.open);

    socket.add('{"ready":true}');
    await until(() => page.state.value == PlayerPageState.ready);
    socket.add('no JSON');
    socket.add('{"at":5000,"plays":true,"problem":""}');
    await until(() => page.isPlaying);
    // It goes on by itself until the next time.
    final now = page.position;
    expect(now, inInclusiveRange(5000, 6500));
    await until(() => page.position > now + 20);

    // At half the speed, half as far
    page.setSpeed(50);
    socket.add('{"at":5000,"plays":true,"speed":50,"problem":""}');
    await until(() => page.speed == 50);
    final since = Stopwatch()..start();
    final from = page.position;
    await until(() => since.elapsedMilliseconds > 200);
    expect(page.position - from, inInclusiveRange(95, since.elapsedMilliseconds * 0.5 + 5));

    page.seek(-5);
    expect(page.position, lessThan(1000));
    page.pause();
    await until(() => told.length == 4);
    expect(told.skip(1), [
      {'do': 'speed', 'percent': 50},
      {'do': 'seek', 'ms': 0.0},
      {'do': 'pause'},
    ]);
    socket.add('{"at":70,"plays":false,"problem":"It is gone."}');
    await until(() => page.problem.isNotEmpty);
    expect((page.position, page.problem), (70.0, 'It is gone.'));

    await page.close();
    await until(() => isClosed);
    expect(page.state.value, PlayerPageState.closed);
  });
}
