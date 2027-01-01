// For the desktop: scores with changes that aren't saved are kept in a folder of the app's own, so that they can be
// brought back if it crashes or the computer does. Browsers have their own way, in web/files.js.

import 'dart:io';
import 'dart:typed_data';

typedef KeptFile = ({String name, String title, DateTime when, Uint8List data});

class Drafts {
  /// For those of each Nightingale that runs, with a folder in it for each
  final Directory root;
  Future<Directory>? _own;
  String _ownPath = '';

  /// While this is locked, others leave the folder alone. The system lets go of it after a crash.
  RandomAccessFile? _lock;

  Drafts(this.root);

  static const String _lockName = 'lock';

  Future<Directory> _make() async {
    await root.create(recursive: true);
    final made = await root.createTemp('${DateTime.now().millisecondsSinceEpoch}-');
    _ownPath = made.path;
    final lock = await File('${made.path}/$_lockName').open(mode: FileMode.write);
    _lock = await lock.lock(FileLock.exclusive);
    return made;
  }

  Future<void> keep(int id, String title, Uint8List data) async {
    final own = await (_own ??= _make());
    final place = '${own.path}/$id';
    await File('$place.title').writeAsString(title);
    // Whole or not at all
    final written = await File('$place.new').writeAsBytes(data, flush: true);
    await written.rename('$place.ngl');
  }

  Future<void> drop(int id) async {
    final own = await _own;
    if (own == null) return;
    for (final kind in ['ngl', 'title', 'new']) {
      final file = File('${own.path}/$id.$kind');
      if (await file.exists()) await file.delete();
    }
  }

  /// Folders of those that don't run any more
  Future<List<Directory>> _lost() async {
    if (!await root.exists()) return const [];
    final lost = <Directory>[];
    await for (final folder in root.list()) {
      if (folder is! Directory || folder.path == _ownPath) continue;
      final file = File('${folder.path}/$_lockName');
      if (await file.exists()) {
        final lock = await file.open(mode: FileMode.append);
        try {
          await lock.lock(FileLock.exclusive);
        } on FileSystemException {
          continue;
        } finally {
          await lock.close();
        }
      }
      lost.add(folder);
    }
    return lost;
  }

  /// Scores with changes that weren't saved when Nightingale stopped
  Future<List<KeptFile>> lost() async {
    final all = <KeptFile>[];
    for (final folder in await _lost()) {
      await for (final file in folder.list()) {
        if (file is! File || !file.path.endsWith('.ngl')) continue;
        final title = File(file.path.replaceFirst(RegExp(r'\.ngl$'), '.title'));
        all.add((
          name: file.path,
          title: await title.exists() ? await title.readAsString() : 'Untitled',
          when: await file.lastModified(),
          data: await file.readAsBytes(),
        ));
      }
    }
    return all..sort((a, b) => a.when.compareTo(b.when));
  }

  Future<void> dropLost() async {
    for (final folder in await _lost()) {
      await folder.delete(recursive: true);
    }
  }

  /// When all is saved or given up, and it stops as it should
  Future<void> close() async {
    final own = await _own;
    _own = null;
    _ownPath = '';
    await _lock?.close();
    _lock = null;
    if (own != null && await own.exists()) await own.delete(recursive: true);
  }
}
