// The player of a recording: SoundCloud's, YouTube's, Vimeo's, or the browser's own for a sound file. In a
// browser it is beside the score, and for the desktop it is on a page in the user's browser.

export 'recording_player_desktop.dart'
    if (dart.library.js_interop) 'recording_player_web.dart';
