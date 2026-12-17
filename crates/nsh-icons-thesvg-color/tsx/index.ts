// Generated NSH module (nshm) entry for `thesvg-color`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-thesvg-color";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "thesvg-color" as const;

export const meta = {
  prefix: "thesvg-color",
  name: "theSVG Color",
  author: "thesvg.org",
  license: "CC0-1.0 AND Apache-2.0 AND MIT AND BSD-3-Clause AND BSD-2-Clause AND MPL-2.0 AND CC-BY-4.0 AND CC-BY-3.0 AND CC-BY-2.5 AND CC-BY-SA-4.0 AND CC-BY-SA-3.0 AND CC-BY-SA-2.5 AND CC-BY-SA-2.0 AND CC-BY-ND-2.0 AND CC-BY-ND-4.0 AND CC-BY-NC-4.0 AND CC-BY-NC-SA-4.0 AND CC-BY-NC-SA-3.0 AND CC-BY-NC-ND-4.0 AND GPL-3.0 AND GPL-3.0-only AND GPL-3.0-or-later AND GPL-2.0 AND GPL-2.0-only AND GPL-2.0-or-later AND AGPL-3.0 AND AGPL-3.0-only AND AGPL-3.0-or-later AND LGPL-3.0 AND LGPL-2.1 AND Unlicense",
  count: 5842,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
