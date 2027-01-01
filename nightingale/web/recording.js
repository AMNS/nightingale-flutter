// The players of recordings that are played along with a score, each from its own site: SoundCloud,
// YouTube, Vimeo, or a sound file somewhere. Nothing of them is loaded until somebody asks for a
// recording, and none of their sound comes here. See lib/recording_player_web.dart.
globalThis.nightingaleRecording = (() => {
  let player = null;
  let problem = '';
  // Where it was when it last said so, and when that was
  let at = 0;
  let since = 0;
  let plays = false;
  let clicks = null;

  function tell(ms, playing) {
    at = ms;
    since = performance.now();
    plays = playing;
  }

  const loaded = {};
  function load(address) {
    loaded[address] ??= new Promise((done, failed) => {
      const script = document.createElement('script');
      script.src = address;
      script.onload = done;
      script.onerror = () => {
        delete loaded[address];
        failed(new Error('The player can’t be reached.'));
      };
      document.head.append(script);
    });
    return loaded[address];
  }

  function frame(element, address) {
    const frame = document.createElement('iframe');
    frame.allow = 'autoplay; encrypted-media';
    frame.style.cssText = 'border: 0; width: 100%; height: 100%';
    frame.src = address;
    element.replaceChildren(frame);
    return frame;
  }

  async function soundCloud(element, address) {
    const url = 'https://w.soundcloud.com/player/?show_comments=false&hide_related=true&url=' +
      encodeURIComponent(address);
    const widget = frame(element, url);
    await load('https://w.soundcloud.com/player/api.js');
    const sound = SC.Widget(widget);
    const is = SC.Widget.Events;
    sound.bind(is.PLAY, (e) => tell(e?.currentPosition ?? at, true));
    sound.bind(is.PLAY_PROGRESS, (e) => tell(e.currentPosition, true));
    sound.bind(is.PAUSE, (e) => tell(e?.currentPosition ?? at, false));
    sound.bind(is.SEEK, (e) => tell(e.currentPosition, plays));
    sound.bind(is.FINISH, () => tell(at, false));
    sound.bind(is.ERROR, () => { problem = 'SoundCloud can’t play this.'; });
    return {
      play: () => sound.play(),
      pause: () => sound.pause(),
      seek: (ms) => sound.seekTo(ms),
    };
  }

  function youTubeId(url) {
    if (url.hostname === 'youtu.be') return url.pathname.slice(1);
    return url.searchParams.get('v') ?? url.pathname.split('/')[2] ?? '';
  }

  async function youTube(element, url) {
    const ready = new Promise((done) => {
      if (globalThis.YT?.Player) return done();
      const before = globalThis.onYouTubeIframeAPIReady;
      globalThis.onYouTubeIframeAPIReady = () => { before?.(); done(); };
    });
    await load('https://www.youtube.com/iframe_api');
    await ready;
    const place = document.createElement('div');
    element.replaceChildren(place);
    const video = await new Promise((done) => {
      const made = new YT.Player(place, {
        width: '100%',
        height: '100%',
        videoId: youTubeId(url),
        playerVars: { playsinline: 1, rel: 0 },
        events: {
          onReady: () => done(made),
          onError: () => { problem = 'YouTube can’t play this here.'; done(made); },
        },
      });
    });
    return {
      play: () => video.playVideo(),
      pause: () => video.pauseVideo(),
      seek: (ms) => video.seekTo(ms / 1000, true),
      look: () => tell(video.getCurrentTime() * 1000, video.getPlayerState() === 1),
    };
  }

  async function vimeo(element, address) {
    await load('https://player.vimeo.com/api/player.js');
    element.replaceChildren();
    const video = new Vimeo.Player(element, { url: address, responsive: false, height: 200 });
    video.on('play', (e) => tell(e.seconds * 1000, true));
    video.on('timeupdate', (e) => tell(e.seconds * 1000, plays));
    video.on('pause', (e) => tell(e.seconds * 1000, false));
    video.on('seeked', (e) => tell(e.seconds * 1000, plays));
    video.on('error', () => { problem = 'Vimeo can’t play this here.'; });
    return {
      play: () => video.play(),
      pause: () => video.pause(),
      seek: (ms) => video.setCurrentTime(ms / 1000),
    };
  }

  function soundFile(element, address) {
    const audio = document.createElement('audio');
    audio.controls = true;
    audio.style.width = '100%';
    audio.src = address;
    audio.onerror = () => { problem = 'There is no sound file at this address that can be played.'; };
    element.replaceChildren(audio);
    return {
      play: () => audio.play().catch((e) => { problem = e.message; }),
      pause: () => audio.pause(),
      seek: (ms) => { audio.currentTime = ms / 1000; },
      look: () => tell(audio.currentTime * 1000, !audio.paused && !audio.ended),
    };
  }

  const isOf = (url, site) => url.hostname === site || url.hostname.endsWith('.' + site);

  return {
    /** Show the player for an address in an element of the page. */
    async show(element, address) {
      this.close();
      const mine = {};
      player = mine;
      try {
        const url = new URL(address);
        let made;
        if (url.protocol !== 'https:') throw new Error('An address begins with https://.');
        if (isOf(url, 'soundcloud.com')) made = await soundCloud(element, address);
        else if (isOf(url, 'youtube.com') || isOf(url, 'youtu.be')) made = await youTube(element, url);
        else if (isOf(url, 'vimeo.com')) made = await vimeo(element, address);
        else made = soundFile(element, address);
        // Another can have been asked for since.
        if (player === mine) player = made;
      } catch (e) {
        if (player === mine) problem = e.message;
      }
    },
    close() {
      player?.pause?.();
      player = null;
      problem = '';
      tell(0, false);
    },
    play() { player?.play?.(); },
    pause() { player?.pause?.(); },
    seek(ms) {
      player?.seek?.(Math.max(0, ms));
      tell(Math.max(0, ms), plays);
    },
    /** Milliseconds from its beginning */
    position() {
      player?.look?.();
      return plays ? at + performance.now() - since : at;
    },
    isPlaying() { return plays; },
    /** What went wrong, or nothing */
    problem() { return problem; },
    /** A click, for a barline */
    click() {
      clicks ??= new AudioContext();
      const now = clicks.currentTime;
      const [tone, volume] = [clicks.createOscillator(), clicks.createGain()];
      tone.frequency.value = 1600;
      volume.gain.setValueAtTime(0.4, now);
      volume.gain.exponentialRampToValueAtTime(0.001, now + 0.05);
      tone.connect(volume).connect(clicks.destination);
      tone.start(now);
      tone.stop(now + 0.06);
    },
    /** The sound of a file as 22,050 samples a second, its channels together */
    async samples(bytes) {
      const context = new OfflineAudioContext(1, 1, 22050);
      const sound = await context.decodeAudioData(bytes.slice().buffer);
      const all = new Float32Array(sound.length);
      for (let c = 0; c < sound.numberOfChannels; c++) {
        const one = sound.getChannelData(c);
        for (let i = 0; i < all.length; i++) all[i] += one[i] / sound.numberOfChannels;
      }
      return all;
    },
  };
})();
