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
  // Times its own speed: what it is asked to play at, and does. SoundCloud only has its own.
  let wantedSpeed = 1;
  let speed = 1;
  let clicks = null;
  // Whether it is to play, if it does or not
  let wanted = false;
  let waiting = 0;

  function tell(ms, playing) {
    at = ms;
    since = performance.now();
    plays = playing;
    if (playing) problem = '';
  }

  /** Flutter makes an element before it puts it on the page. */
  async function isOnPage(element) {
    while (!element.isConnected) await new Promise((done) => setTimeout(done, 20));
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

  // Its Share button adds who shared it and where, which its own player doesn't understand.
  function soundCloudAddress(url) {
    const secret = url.searchParams.get('secret_token');
    const site = url.hostname === 'm.soundcloud.com' ? 'soundcloud.com' : url.hostname;
    return `https://${site}${url.pathname}` + (secret ? `?secret_token=${secret}` : '');
  }

  /** The address that SoundCloud's own embedding code has for a recording */
  async function soundCloudTrack(address) {
    const answer = await fetch('https://soundcloud.com/oembed?format=json&url=' + encodeURIComponent(address));
    if (!answer.ok) throw new Error(`SoundCloud says ${answer.status}`);
    const page = new DOMParser().parseFromString((await answer.json()).html, 'text/html');
    return new URL(page.querySelector('iframe').src).searchParams.get('url');
  }

  async function soundCloud(element, url) {
    const address = soundCloudAddress(url);
    const options = 'show_comments=false&hide_related=true';
    // Its script has to be there before its player is, which says only once that it is ready. And it tells
    // players apart by their windows, which they only have on the page.
    await load('https://w.soundcloud.com/player/api.js');
    const widget = frame(element,
      `https://w.soundcloud.com/player/?${options}&url=${encodeURIComponent(address)}`);
    const sound = SC.Widget(widget);
    const is = SC.Widget.Events;
    const ready = new Promise((done) => sound.bind(is.READY, done));
    // Until it has begun once, it doesn't go anywhere else.
    let begun = false;
    let target = null;
    const heard = {
      [is.PLAY]: (e) => {
        begun = true;
        if (target === null) return tell(e?.currentPosition ?? at, true);
        tell(target, true);
        sound.seekTo(target);
        target = null;
      },
      [is.PLAY_PROGRESS]: (e) => tell(e.currentPosition, true),
      [is.PAUSE]: (e) => tell(e?.currentPosition ?? at, false),
      [is.SEEK]: (e) => tell(e.currentPosition, plays),
      [is.FINISH]: () => tell(at, false),
    };
    const listen = () => {
      for (const [what, then] of Object.entries(heard)) {
        sound.unbind(what);
        sound.bind(what, then);
      }
    };
    listen();
    // If the page moves it, it begins anew and has forgotten who listens.
    let times = 0;
    widget.addEventListener('load', () => { if (++times > 1) listen(); });
    let again = false;
    sound.bind(is.ERROR, async () => {
      const mine = player;
      if (!again) {
        again = true;
        try {
          const track = await soundCloudTrack(address);
          if (player === mine && track) {
            return sound.load(track, { show_comments: false, hide_related: true });
          }
        } catch (e) {
          console.warn('[Nightingale] SoundCloud:', e);
        }
      }
      if (player === mine) {
        problem = 'SoundCloud can’t play this here. Its owner has to allow that it is played outside ' +
          'SoundCloud, among the permissions of the track.';
      }
    });
    return {
      play: () => ready.then(() => { if (wanted) sound.play(); }),
      pause: () => sound.pause(),
      seek: (ms) => ready.then(() => {
        if (begun) sound.seekTo(ms);
        else target = ms;
      }),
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
      setSpeed: (to) => video.setPlaybackRate(to),
      look: () => {
        speed = video.getPlaybackRate();
        tell(video.getCurrentTime() * 1000, video.getPlayerState() === 1);
      },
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
    video.on('playbackratechange', (e) => { tell(e.seconds * 1000, plays); speed = e.playbackRate; });
    video.on('error', () => { problem = 'Vimeo can’t play this here.'; });
    return {
      play: () => video.play(),
      pause: () => video.pause(),
      seek: (ms) => video.setCurrentTime(ms / 1000),
      // Not every owner allows it.
      setSpeed: (to) => video.setPlaybackRate(to).catch(() => {}),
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
      setSpeed: (to) => { audio.playbackRate = speed = to; },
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
        await isOnPage(element);
        if (isOf(url, 'soundcloud.com')) made = await soundCloud(element, url);
        else if (isOf(url, 'youtube.com') || isOf(url, 'youtu.be')) made = await youTube(element, url);
        else if (isOf(url, 'vimeo.com')) made = await vimeo(element, address);
        else made = soundFile(element, address);
        // Another can have been asked for since.
        if (player === mine) {
          player = made;
          player.setSpeed?.(wantedSpeed);
          if (wanted) this.play();
        } else {
          made.pause();
        }
      } catch (e) {
        if (player === mine) problem = e.message;
      }
    },
    close() {
      this.pause();
      player = null;
      problem = '';
      speed = 1;
      tell(0, false);
    },
    play() {
      wanted = true;
      const mine = player;
      mine?.play?.();
      // Some browsers, such as Safari, want a click in the player itself.
      clearTimeout(waiting);
      waiting = setTimeout(() => {
        if (wanted && !plays && player === mine && !problem) {
          problem = 'The player hasn’t begun. Press play in the player itself once: some browsers want that ' +
            'before they let a page do it.';
        }
      }, 5000);
    },
    pause() {
      wanted = false;
      clearTimeout(waiting);
      player?.pause?.();
    },
    seek(ms) {
      player?.seek?.(Math.max(0, ms));
      tell(Math.max(0, ms), plays);
    },
    /** Play at this many percent of its speed, if the player can. */
    setSpeed(percent) {
      wantedSpeed = percent / 100;
      player?.setSpeed?.(wantedSpeed);
    },
    /** In percent, what it really plays at */
    speed() {
      player?.look?.();
      return Math.round(speed * 100);
    },
    /** Milliseconds from its beginning */
    position() {
      player?.look?.();
      return plays ? at + (performance.now() - since) * speed : at;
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
