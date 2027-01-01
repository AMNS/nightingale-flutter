// What a browser has for files: those on the disk, if it lets a page write to them, and a place of its own,
// for scores and for changes that weren't saved. Elsewhere there is nothing of this: the system has files.

export 'browser_files_none.dart'
    if (dart.library.js_interop) 'browser_files_web.dart';
