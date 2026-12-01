// Genera il personaggio di base del companion (ADR 0033): Pino, una creaturina
// "pino ghiacciato" nei colori dell'app, con un SVG animato per ogni stato.
// Uscita: crates/core/assets/companions/pino/ (companion.json e gli SVG), che
// il nucleo include nell'eseguibile. Uso: node scripts/companion-pino.mjs
//
// Le animazioni sono CSS dentro l'SVG: funzionano anche mostrandolo con <img>,
// dove gli script non girano.

import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const out = join(dirname(fileURLToPath(import.meta.url)), "..", "crates", "core", "assets", "companions", "pino");
mkdirSync(out, { recursive: true });

const PINE = ["#2f8a70", "#1d5444"];
const ICE = "#e9f7fd";
const GLACIER = "#8fd3ef";

// ── Pezzi ───────────────────────────────────────────────────────────────

const tier = (top, left, right, base) =>
  `<path d="M100 ${top} L${right} ${base} Q100 ${base + 9} ${left} ${base} Z" fill="url(#pine)" stroke="url(#pine)" stroke-width="10" stroke-linejoin="round"/>`;

/** Il bordo di neve in cima a un piano: una frangia ondulata. */
const snow = (y, half) => {
  const l = 100 - half;
  const r = 100 + half;
  return `<path d="M${l} ${y} Q${l + half * 0.25} ${y + 9} ${l + half * 0.5} ${y + 3} Q${100} ${y + 12} ${r - half * 0.5} ${y + 3} Q${r - half * 0.25} ${y + 9} ${r} ${y} L100 ${y - half * 1.25} Z" fill="${ICE}"/>`;
};

const body = `
  ${tier(70, 28, 172, 176)}
  ${tier(44, 44, 156, 124)}
  ${tier(20, 62, 138, 80)}
  ${snow(36, 24)}
  <path d="M100 14 Q109 24 104 34 Q100 30 96 34 Q91 24 100 14 Z" fill="${ICE}"/>
  ${snow(62, 30)}
  ${snow(88, 36)}
  <g fill="${GLACIER}" opacity="0.55">
    <circle cx="70" cy="105" r="2.5"/><circle cx="133" cy="98" r="2"/><circle cx="60" cy="160" r="2.5"/>
    <circle cx="146" cy="150" r="2.5"/><circle cx="118" cy="66" r="2"/>
  </g>`;

const feet = (kind) => {
  if (kind === "sit")
    return `<ellipse cx="78" cy="186" rx="15" ry="8" fill="#6b4a33"/><ellipse cx="122" cy="186" rx="15" ry="8" fill="#6b4a33"/>`;
  if (kind === "walk")
    return `<g class="foot-a"><ellipse cx="86" cy="186" rx="10" ry="8" fill="#6b4a33"/></g><g class="foot-b"><ellipse cx="114" cy="186" rx="10" ry="8" fill="#6b4a33"/></g>`;
  if (kind === "dangle")
    return `<g class="dangle"><rect x="80" y="176" width="10" height="20" rx="5" fill="#6b4a33"/><rect x="110" y="176" width="10" height="20" rx="5" fill="#6b4a33"/></g>`;
  return `<ellipse cx="86" cy="186" rx="10" ry="8" fill="#6b4a33"/><ellipse cx="114" cy="186" rx="10" ry="8" fill="#6b4a33"/>`;
};

const EYE_L = 82;
const EYE_R = 118;
const EYE_Y = 134;

/** Gli occhi: `look` sposta le pupille di [dx, dy]. */
const eyes = (kind, look = [0, 0]) => {
  const [dx, dy] = look;
  const pair = (draw) => draw(EYE_L) + draw(EYE_R);
  switch (kind) {
    case "closed":
      return pair((x) => `<path d="M${x - 8} ${EYE_Y} Q${x} ${EYE_Y + 7} ${x + 8} ${EYE_Y}" fill="none" stroke="#0b2a22" stroke-width="3" stroke-linecap="round"/>`);
    case "happy":
      return pair((x) => `<path d="M${x - 8} ${EYE_Y + 3} Q${x} ${EYE_Y - 8} ${x + 8} ${EYE_Y + 3}" fill="none" stroke="#0b2a22" stroke-width="3.5" stroke-linecap="round"/>`);
    case "half":
      return pair(
        (x) =>
          `<ellipse cx="${x}" cy="${EYE_Y}" rx="9" ry="10" fill="#fff"/><circle cx="${x + dx}" cy="${EYE_Y + 3 + dy}" r="5" fill="#0b2a22"/>` +
          `<path d="M${x - 10} ${EYE_Y + 1} A10 12 0 0 1 ${x + 10} ${EYE_Y + 1} Z" fill="#287560"/><path d="M${x - 10} ${EYE_Y + 1} H${x + 10}" stroke="#0b2a22" stroke-width="2.5" stroke-linecap="round"/>`,
      );
    case "sad":
      return pair(
        (x) =>
          `<ellipse cx="${x}" cy="${EYE_Y + 1}" rx="8" ry="9" fill="#fff"/><circle cx="${x}" cy="${EYE_Y + 4}" r="4.5" fill="#0b2a22"/>` +
          `<path d="M${x - 9} ${EYE_Y - 12 + (x < 100 ? 4 : -2)} L${x + 9} ${EYE_Y - 12 + (x < 100 ? -2 : 4)}" stroke="#0b2a22" stroke-width="2.5" stroke-linecap="round"/>`,
      );
    case "wide":
      return pair(
        (x) =>
          `<ellipse cx="${x}" cy="${EYE_Y - 1}" rx="11" ry="13" fill="#fff"/><circle cx="${x + dx}" cy="${EYE_Y - 1 + dy}" r="4" fill="#0b2a22"/>`,
      );
    default:
      return `<g class="blink">${pair(
        (x) =>
          `<ellipse cx="${x}" cy="${EYE_Y}" rx="9" ry="11" fill="#fff"/><circle cx="${x + dx}" cy="${EYE_Y + 1 + dy}" r="5.5" fill="#0b2a22"/><circle cx="${x + dx + 2}" cy="${EYE_Y - 2 + dy}" r="1.8" fill="#fff"/>`,
      )}</g>`;
  }
};

const cheeks = `<ellipse cx="68" cy="150" rx="7" ry="4" fill="${GLACIER}" opacity="0.6"/><ellipse cx="132" cy="150" rx="7" ry="4" fill="${GLACIER}" opacity="0.6"/>`;

const mouth = (kind) => {
  switch (kind) {
    case "open":
      return `<ellipse cx="100" cy="156" rx="7" ry="6" fill="#0b2a22"/><ellipse cx="100" cy="159" rx="4" ry="2.5" fill="#e07a7a"/>`;
    case "talk":
      return `<g class="talk"><ellipse cx="100" cy="156" rx="7" ry="6" fill="#0b2a22"/></g>`;
    case "o":
      return `<ellipse cx="100" cy="157" rx="5" ry="6.5" fill="#0b2a22"/>`;
    case "big":
      return `<path d="M88 151 Q100 168 112 151 Z" fill="#0b2a22"/><path d="M93 157 Q100 162 107 157" fill="#e07a7a"/>`;
    case "flat":
      return `<path d="M93 156 H107" stroke="#0b2a22" stroke-width="3" stroke-linecap="round"/>`;
    case "frown":
      return `<path d="M91 159 Q100 151 109 159" fill="none" stroke="#0b2a22" stroke-width="3" stroke-linecap="round"/>`;
    case "small":
      return `<path d="M96 155 Q100 158 104 155" fill="none" stroke="#0b2a22" stroke-width="2.5" stroke-linecap="round"/>`;
    default:
      return `<path d="M90 152 Q100 162 110 152" fill="none" stroke="#0b2a22" stroke-width="3" stroke-linecap="round"/>`;
  }
};

const extras = {
  zzz: `<g class="zzz" fill="#3f9cc2" font-family="Segoe UI, sans-serif" font-weight="700"><text x="146" y="58" font-size="16">z</text><text x="158" y="40" font-size="12">z</text><text x="168" y="26" font-size="9">z</text></g>`,
  dots: `<g class="dots" fill="#3f9cc2"><circle cx="142" cy="40" r="4"/><circle cx="156" cy="32" r="5"/><circle cx="172" cy="22" r="6"/></g>`,
  waves: `<g class="waves" fill="none" stroke="#3f9cc2" stroke-width="3" stroke-linecap="round"><path d="M160 120 Q168 132 160 144"/><path d="M168 112 Q180 132 168 152"/><path d="M40 120 Q32 132 40 144"/><path d="M32 112 Q20 132 32 152"/></g>`,
  sparkles: `<g class="sparkle" fill="${GLACIER}"><path d="M40 60 l3 8 l8 3 l-8 3 l-3 8 l-3 -8 l-8 -3 l8 -3 Z"/><path d="M162 46 l2 6 l6 2 l-6 2 l-2 6 l-2 -6 l-6 -2 l6 -2 Z"/></g>`,
  tear: `<path class="tear" d="M${EYE_R + 6} ${EYE_Y + 10} q4 7 0 10 q-4 -3 0 -10 Z" fill="${GLACIER}"/>`,
  bang: `<g class="bang"><rect x="160" y="40" width="7" height="22" rx="3.5" fill="#d9534f"/><circle cx="163.5" cy="70" r="4" fill="#d9534f"/></g>`,
  puff: `<g class="puff" fill="${ICE}" opacity="0.9"><circle cx="128" cy="160" r="5"/><circle cx="138" cy="156" r="6.5"/><circle cx="150" cy="152" r="8"/></g>`,
  // Un rametto che saluta (fase 4: quando torni al PC).
  hand: `<g class="wave-hand"><path d="M150 150 Q166 136 170 116" fill="none" stroke="#1d5444" stroke-width="7" stroke-linecap="round"/><path d="M170 116 l-8 -6 M170 116 l2 -10 M170 116 l9 -4" stroke="url(#pine)" stroke-width="5" stroke-linecap="round"/></g>`,
  blindfold: `<g><path d="M58 124 Q100 116 142 124 L142 144 Q100 136 58 144 Z" fill="${ICE}" stroke="${GLACIER}" stroke-width="2"/><g stroke="#3f9cc2" stroke-width="2" stroke-linecap="round"><path d="M100 124 v14 M94 128 l12 6 M106 128 l-12 6"/></g></g>`,
};

// ── Animazioni ──────────────────────────────────────────────────────────

const css = `
.body{transform-origin:100px 190px;transform-box:view-box}
.breathe{animation:breathe 3.2s ease-in-out infinite}
.breathe-slow{animation:breathe 5s ease-in-out infinite}
.bob{animation:bob .5s ease-in-out infinite}
.bounce{animation:bounce .9s ease-in-out infinite}
.jump{animation:jump 1.2s ease-out infinite}
.sway{animation:sway 4s ease-in-out infinite}
.swing{transform-origin:100px 10px;transform-box:view-box;animation:swing 1.4s ease-in-out infinite}
.sag{animation:sag 3.6s ease-in-out infinite}
.blink{transform-origin:100px ${EYE_Y}px;transform-box:view-box;animation:blink 4.6s infinite}
.talk{transform-origin:100px 156px;transform-box:view-box;animation:talk .28s ease-in-out infinite alternate}
.foot-a{animation:step .5s ease-in-out infinite}
.foot-b{animation:step .5s ease-in-out infinite reverse}
.dangle{transform-origin:100px 178px;transform-box:view-box;animation:dangle .7s ease-in-out infinite alternate}
.zzz{animation:float 3s ease-in-out infinite}
.dots circle{animation:dot 1.2s ease-in-out infinite}
.dots circle:nth-child(2){animation-delay:.2s}.dots circle:nth-child(3){animation-delay:.4s}
.waves{animation:pulse 1.2s ease-in-out infinite}
.sparkle{animation:pulse 1s ease-in-out infinite}
.tear{animation:drop 2.4s ease-in infinite}
.bang{animation:pulse .6s ease-in-out infinite}
.puff{animation:puff 4s ease-out infinite}
.wave-hand{transform-origin:150px 150px;transform-box:view-box;animation:wave .45s ease-in-out infinite alternate}
@keyframes breathe{0%,100%{transform:scale(1,1)}50%{transform:scale(1.02,.975)}}
@keyframes bob{0%,100%{transform:translateY(0)}50%{transform:translateY(-4px)}}
@keyframes bounce{0%,100%{transform:translateY(0) scale(1,1)}30%{transform:translateY(-10px) scale(.98,1.03)}60%{transform:translateY(0) scale(1.04,.96)}}
@keyframes jump{0%{transform:translateY(0)}15%{transform:translateY(-14px)}35%,100%{transform:translateY(0)}}
@keyframes sway{0%,100%{transform:rotate(-2deg)}50%{transform:rotate(2deg)}}
@keyframes swing{0%,100%{transform:rotate(-7deg)}50%{transform:rotate(7deg)}}
@keyframes sag{0%,100%{transform:translateY(3px) scale(1.02,.97)}50%{transform:translateY(4px) scale(1.03,.96)}}
@keyframes blink{0%,94%,100%{transform:scaleY(1)}96%{transform:scaleY(.1)}}
@keyframes talk{from{transform:scaleY(.25)}to{transform:scaleY(1)}}
@keyframes step{0%,100%{transform:translateY(0)}50%{transform:translateY(-5px)}}
@keyframes dangle{from{transform:rotate(-10deg)}to{transform:rotate(10deg)}}
@keyframes float{0%{transform:translateY(4px);opacity:.3}50%{opacity:1}100%{transform:translateY(-6px);opacity:.3}}
@keyframes dot{0%,100%{opacity:.25}50%{opacity:1}}
@keyframes pulse{0%,100%{opacity:.35}50%{opacity:1}}
@keyframes drop{0%{transform:translateY(0);opacity:1}80%{opacity:1}100%{transform:translateY(16px);opacity:0}}
@keyframes wave{from{transform:rotate(-14deg)}to{transform:rotate(12deg)}}
@keyframes puff{0%{transform:translateX(0);opacity:0}20%{opacity:.9}100%{transform:translateX(14px);opacity:0}}
@media (prefers-reduced-motion: reduce){*{animation:none!important}}`;

const svg = ({ motion = "breathe", feetKind = "stand", eyesKind = "open", look, mouthKind = "smile", extra = [], shift = 0 }) => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 200" width="200" height="200">
<defs><linearGradient id="pine" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="${PINE[0]}"/><stop offset="1" stop-color="${PINE[1]}"/></linearGradient></defs>
<style>${css}</style>
<ellipse cx="100" cy="194" rx="${feetKind === "dangle" ? 34 : 46}" ry="5" fill="#0b2a22" opacity="0.18"/>
<g class="${motion === "swing" ? "swing" : ""}">
${feet(feetKind)}
<g class="body ${motion === "swing" ? "" : motion}"><g transform="translate(${shift} ${feetKind === "sit" ? 6 : 0})">
${body}
${cheeks}
${eyes(eyesKind, look)}
${mouth(mouthKind)}
</g></g>
</g>
${extra.map((e) => extras[e]).join("\n")}
</svg>
`;

const STATES = {
  idle: {},
  walk: { motion: "bob", feetKind: "walk", look: [3, 0], shift: 2 },
  sit: { motion: "breathe-slow", feetKind: "sit", mouthKind: "small" },
  bored: { motion: "sway", feetKind: "sit", eyesKind: "half", mouthKind: "flat", extra: ["puff"] },
  sleep: { motion: "breathe-slow", feetKind: "sit", eyesKind: "closed", mouthKind: "small", extra: ["zzz"] },
  drag: { motion: "swing", feetKind: "dangle", eyesKind: "wide", mouthKind: "o" },
  listen: { eyesKind: "wide", look: [0, -3], mouthKind: "small", extra: ["waves"] },
  think: { motion: "sway", look: [-3, -4], mouthKind: "flat", extra: ["dots"] },
  talk: { mouthKind: "talk" },
  mouthClosed: { mouthKind: "smile" },
  mouthOpen: { mouthKind: "open" },
  happy: { motion: "bounce", eyesKind: "happy", mouthKind: "big", extra: ["sparkles"] },
  sad: { motion: "sag", eyesKind: "sad", mouthKind: "frown", extra: ["tear"] },
  surprised: { motion: "jump", eyesKind: "wide", mouthKind: "o", extra: ["bang"] },
  noLook: { mouthKind: "small", extra: ["blindfold"] },
  wave: { motion: "bob", eyesKind: "happy", mouthKind: "big", extra: ["hand"] },
};

const states = {};
for (const [name, spec] of Object.entries(STATES)) {
  const file = `${name.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase())}.svg`;
  writeFileSync(join(out, file), svg(spec));
  states[name] = file;
}

const manifest = {
  format: 1,
  name: "Pino",
  description: "Un piccolo pino ghiacciato che vive sul desktop.",
  author: "PersonAIly Hub",
  license: "Apache-2.0",
  personality:
    "Sei Pino, un piccolo pino ghiacciato che vive sul desktop dell'utente. Sei curioso, gentile e un po' buffo; rispondi in poche frasi, con calore, e quando serve aiuti davvero.",
  avatar: { type: "images", walkFacing: "right", states },
};
writeFileSync(join(out, "companion.json"), JSON.stringify(manifest, null, 2) + "\n");
console.log(`Pino: ${Object.keys(states).length} stati in ${out}`);
