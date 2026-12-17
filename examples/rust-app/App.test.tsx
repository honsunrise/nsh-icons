import { open, test } from "nsh/test";

test("Standalone Rust NSH app renders Lucide, Kubai, and Tabler icons", async () => {
  const app = await open(".", { platform: "macos", width: 640, height: 400 });
  await app.waitFor("Standalone Rust nshm example");
  await app.waitFor("label:Settings");
  await app.waitFor("label:File set folder");
  await app.waitFor("label:Tabler home");
  await app.waitFor("label:Kubai folder");
  await app.press("label:Use dark theme");
  await app.waitFor("label:Use light theme");
});
