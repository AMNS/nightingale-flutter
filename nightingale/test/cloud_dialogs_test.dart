// Opening from cloud storage and saving to it, with a stand-in for it. No Rust bridge calls.

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:nightingale/cloud.dart';
import 'package:nightingale/cloud_dialogs.dart';

class _File extends CloudFile {
  @override
  final String name;

  _File(this.name);

  @override
  DateTime get when => DateTime(2027);
}

class _Cloud extends Cloud {
  @override
  bool isSignedIn;

  /// What the next things do that can go wrong
  bool agrees = true;
  String? problem;

  _Cloud({required this.isSignedIn});

  @override
  String get title => 'Somewhere';

  @override
  Future<bool> signIn() async => isSignedIn = agrees;

  @override
  void cancel() {}

  @override
  Future<void> signOut() async => isSignedIn = false;

  @override
  Future<List<CloudFile>> list() async {
    final why = problem;
    if (why != null) throw Exception(why);
    return [_File('March.ngl'), _File('Old/Waltz.ngl')];
  }

  @override
  bool get canPick => true;

  @override
  Future<CloudFile?> pick() async => _File('Else.ngl');

  @override
  Future<({String path, Uint8List data})> open(CloudFile file) async =>
      (path: '/cloud/${file.name}', data: Uint8List(1));

  @override
  String place(String name, {CloudFile? instead}) =>
      instead == null ? 'new $name' : 'instead of ${instead.name}';
}

void main() {
  Future<BuildContext> page(WidgetTester tester) async {
    late BuildContext context;
    await tester.pumpWidget(
      MaterialApp(
        home: Builder(
          builder: (c) {
            context = c;
            return const SizedBox();
          },
        ),
      ),
    );
    return context;
  }

  testWidgets('a score is opened after signing in', (tester) async {
    final context = await page(tester);
    final cloud = _Cloud(isSignedIn: false)..agrees = false;
    Future<void> tap(String text) async {
      await tester.tap(find.text(text));
      await tester.pumpAndSettle();
    }

    var result = openFromCloud(context, cloud);
    await tester.pumpAndSettle();
    await tap('Sign in to Somewhere…');
    // The user thought better of it.
    expect(find.text('March.ngl'), findsNothing);
    cloud
      ..agrees = true
      ..problem = 'It is closed.';
    await tap('Sign in to Somewhere…');
    expect(find.text('It is closed.'), findsOneWidget);
    cloud.problem = null;
    await tap('Try Again');
    await tap('Old/Waltz.ngl');
    expect((await result)?.path, '/cloud/Old/Waltz.ngl');

    result = openFromCloud(context, cloud);
    await tester.pumpAndSettle();
    await tap('Other Files…');
    expect((await result)?.path, '/cloud/Else.ngl');

    result = openFromCloud(context, cloud);
    await tester.pumpAndSettle();
    await tap('Sign Out');
    expect(find.text('March.ngl'), findsNothing);
    await tap('Cancel');
    expect(await result, null);
  });

  testWidgets('a score is saved as a new file, or in place of one', (tester) async {
    final context = await page(tester);
    final cloud = _Cloud(isSignedIn: true);
    var result = askCloudPlace(context, cloud, name: 'Untitled-1.ngl');
    await tester.pumpAndSettle();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(await result, 'new Untitled-1.ngl');

    result = askCloudPlace(context, cloud, name: 'Untitled-1.ngl');
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'march');
    await tester.pump();
    expect(find.textContaining('It will be replaced'), findsOneWidget);
    await tester.tap(find.text('Old/Waltz.ngl'));
    await tester.pump();
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(await result, 'instead of Old/Waltz.ngl');
  });
}
