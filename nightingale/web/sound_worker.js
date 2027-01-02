// Makes the sound, apart from the page, which stays free meanwhile. It is the same engine, a
// second time: see rust/src/audio_web.rs, which starts this and says what it is to do.
const asked = new URL(location).searchParams;
const sounds = asked.get('sounds');
// Of the same build as the page, and not an old one that a cache has
importScripts(`pkg/rust_lib_nightingale.js?v=${asked.get('v')}`);

async function begin() {
  const engine = wasm_bindgen({ module_or_path: 'pkg/rust_lib_nightingale_bg.wasm' });
  const file = await fetch(sounds);
  if (!file.ok) throw new Error(`${file.status} ${file.statusText}`);
  // Say how much is there. The length is unknown if it is compressed on its way.
  const length = +(file.headers.get('content-length') ?? 0);
  const parts = [];
  let had = 0;
  let said = 0;
  for (const reader = file.body.getReader(); ;) {
    const { done, value } = await reader.read();
    if (done) break;
    parts.push(value);
    had += value.length;
    const percent = Math.min(99, Math.floor(100 * had / (length || Infinity)));
    if (percent > said) postMessage(said = percent);
  }
  const data = new Uint8Array(await new Blob(parts).arrayBuffer());
  await engine;
  wasm_bindgen.sound_load(data);
  postMessage('ready');
}

const ready = begin();
ready.catch((e) => postMessage(`${e.message ?? e}`));

// Numbers are something to do. `[rate, how many]` is for pieces of sound.
onmessage = async ({ data }) => {
  await ready;
  if (!Array.isArray(data)) return wasm_bindgen.sound_ask(data);
  const [rate, count] = data;
  for (let i = 0; i < count; i++) {
    const piece = wasm_bindgen.sound_make(rate);
    postMessage(piece, [piece.buffer]);
  }
};
