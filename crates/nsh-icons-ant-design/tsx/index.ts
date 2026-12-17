// Generated NSH module (nshm) entry for `ant-design`.
// Usage:
//   import { Icon } from "nsh-icons-core";
//   import { icon } from "nsh-icons-ant-design";
//   <Icon icon={icon("home")} size={20} class="text-foreground" />

export const prefix = "ant-design" as const;

export const meta = {
  prefix: "ant-design",
  name: "Ant Design Icons",
  author: "HeskeyBaozi",
  license: "MIT",
  count: 848,
} as const;

/** Returns an `nsh-icon://` URI resolved natively by `<Icon />` from `nsh-icons-core`. */
export function icon(name: string): string {
  return `nsh-icon://${prefix}/${name}`;
}
