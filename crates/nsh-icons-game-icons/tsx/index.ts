// Generated NSH module (nshm) entry for `game-icons`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-game-icons";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "game-icons" as const;

export const meta = {
  prefix: "game-icons",
  name: "Game Icons",
  author: "Lorc, Delapouite, John Colburn and other Game Icons contributors",
  license: "CC-BY-3.0",
  count: 4239,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
