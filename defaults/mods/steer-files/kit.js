// steer-kit: barrel entry combining pure UI primitives (./ui.js) and the
// host/agent/git bridge (./host.js). Copied into each defaults/mods/steer-*/
// by scripts/steer-tokens.ts (mods can't import each other); edit in
// defaults/steer-kit/, never in a mod folder.

export * from "./ui.js";
export * from "./host.js";

import { letterTile } from "./ui.js";
import { agentOf } from "./host.js";

/** The agent mark for a terminal: its agent's letter, `$` for a shell. */
export function tag(t, program, app) {
  const a = agentOf(program, app);
  return letterTile(t, a?.letter ?? (program?.shell ? "$" : (program?.name ?? "?").charAt(0).toUpperCase()), a?.tone ?? null);
}
