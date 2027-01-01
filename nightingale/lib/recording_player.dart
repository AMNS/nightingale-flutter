// The player of a recording, in a browser: SoundCloud's, YouTube's, Vimeo's, or the browser's own for
// a sound file. Elsewhere there is none yet.

export 'recording_player_none.dart'
    if (dart.library.js_interop) 'recording_player_web.dart';
