// биты совпадают с Button в games/src/pad.rs
const BUTTON = { Left: 1, Right: 2, Up: 4, Down: 8, A: 16, B: 32 };
// числа совпадают с Phase в games/src/lib.rs
const PHASE = { playing: 0, lost: 1, won: 2 };

// code, а не key: управление не зависит от раскладки
const KEYS = {
  ArrowLeft: BUTTON.Left,
  KeyA: BUTTON.Left,
  ArrowRight: BUTTON.Right,
  KeyD: BUTTON.Right,
  ArrowUp: BUTTON.Up,
  KeyW: BUTTON.Up,
  ArrowDown: BUTTON.Down,
  KeyS: BUTTON.Down,
  Space: BUTTON.A,
  KeyZ: BUTTON.A,
  KeyX: BUTTON.B,
  KeyK: BUTTON.B,
};

const TICK_MS = 1000 / 60;
// после подвисания игра не догоняет время рывком
const MAX_TICKS_PER_FRAME = 5;

const root = document.querySelector(".game");
const canvas = root.querySelector(".game__canvas");
const cover = root.querySelector(".game__cover");
const readings = [...root.querySelectorAll(".game__hud dd")];
const context = canvas.getContext("2d");

const wasm = await load(root.dataset.wasm);

let session = null;
let running = false;
let held = 0;
// нажатие короче одного тика тоже должно дойти до игры
let tapped = 0;
let lastTime = 0;
let debt = 0;

restart();
showCover("▶ start");

cover.addEventListener("click", play);
addEventListener("keydown", onKeyDown);
addEventListener("keyup", (event) => release(KEYS[event.code] ?? 0));
addEventListener("blur", pause);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) pause();
});
for (const button of root.querySelectorAll("[data-button]")) {
  const bit = BUTTON[button.dataset.button];
  button.addEventListener("pointerdown", (event) => {
    event.preventDefault();
    button.setPointerCapture(event.pointerId);
    press(bit);
  });
  button.addEventListener("lostpointercapture", () => release(bit));
  button.addEventListener("contextmenu", (event) => event.preventDefault());
}

async function load(url) {
  try {
    const { instance } = await WebAssembly.instantiateStreaming(fetch(url));
    return instance.exports;
  } catch (error) {
    cover.textContent = "could not load the game";
    throw error;
  }
}

function restart() {
  if (session !== null) wasm.stop(session);
  const seed = crypto.getRandomValues(new Uint32Array(1))[0];
  session = wasm[`start_${root.dataset.game}`](seed);
  canvas.width = wasm.width(session);
  canvas.height = wasm.height(session);
  draw();
}

function play() {
  if (running) return;
  if (wasm.phase(session) !== PHASE.playing) restart();
  running = true;
  held = 0;
  tapped = 0;
  debt = 0;
  lastTime = performance.now();
  cover.hidden = true;
  requestAnimationFrame(frame);
}

function pause() {
  if (!running) return;
  running = false;
  showCover("▶ continue");
}

function showCover(text) {
  cover.textContent = text;
  cover.disabled = false;
  cover.hidden = false;
}

function frame(time) {
  if (!running) return;

  debt = Math.min(debt + Math.max(time - lastTime, 0), TICK_MS * MAX_TICKS_PER_FRAME);
  lastTime = time;
  while (debt >= TICK_MS) {
    wasm.tick(session, held | tapped);
    tapped = 0;
    debt -= TICK_MS;
  }
  draw();

  const phase = wasm.phase(session);
  if (phase !== PHASE.playing) {
    running = false;
    showCover(phase === PHASE.won ? "✓ all fixed · play again" : "✗ game over · try again");
    return;
  }
  requestAnimationFrame(frame);
}

function draw() {
  // память wasm может вырасти и переехать, поэтому буфер берётся каждый раз
  const bytes = new Uint8ClampedArray(
    wasm.memory.buffer,
    wasm.pixels(session),
    canvas.width * canvas.height * 4,
  );
  context.putImageData(new ImageData(bytes, canvas.width), 0, 0);
  readings.forEach((reading, index) => {
    const text = String(wasm.stat(session, index));
    if (reading.textContent !== text) reading.textContent = text;
  });
}

function onKeyDown(event) {
  if (event.ctrlKey || event.metaKey || event.altKey) return;
  if (event.code === "Enter" && !running && !event.target.closest("a")) {
    event.preventDefault();
    if (!event.repeat) play();
    return;
  }
  if (!running) return;
  if (event.code === "KeyP" || event.code === "Escape") {
    pause();
    return;
  }

  const bit = KEYS[event.code];
  if (bit === undefined) return;
  event.preventDefault();
  if (!event.repeat) press(bit);
}

function press(bit) {
  held |= bit;
  tapped |= bit;
}

function release(bit) {
  held &= ~bit;
}
