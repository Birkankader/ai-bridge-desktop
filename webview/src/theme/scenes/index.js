/*
 * From Claude Terminal (src/renderer/ambience/scenes), Copyright (C) 2026 Yanis Benyacine,
 * under the GNU General Public License version 3: see LICENSE in this folder.
 * Changed for AI Bridge on 2026-12-28: an ES module instead of a CommonJS one.
 */
import aurora from './aurora.js';
import autumn from './autumn.js';
import bokeh from './bokeh.js';
import campfire from './campfire.js';
import city from './city.js';
import desert from './desert.js';
import forest from './forest.js';
import gradient from './gradient.js';
import meadow from './meadow.js';
import neonrain from './neonrain.js';
import ocean from './ocean.js';
import rain from './rain.js';
import sakura from './sakura.js';
import snow from './snow.js';
import space from './space.js';
import synthwave from './synthwave.js';
import underwater from './underwater.js';
import zen from './zen.js';

/** Every scene by its id. One chunk of its own, loaded when a live scene is first shown. */
export const SCENES = {
  aurora,
  autumn,
  bokeh,
  campfire,
  city,
  desert,
  forest,
  gradient,
  meadow,
  neonrain,
  ocean,
  rain,
  sakura,
  snow,
  space,
  synthwave,
  underwater,
  zen,
};
