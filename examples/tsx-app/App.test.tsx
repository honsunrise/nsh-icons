import { open, test } from "nsh/test";

test("nsh-icons nshm renders Lucide, Kubai, and Tabler icons in TSX", async () => {
  const app = await open(".", { platform: "macos", width: 640, height: 400 });
  await app.waitFor("label:Settings");
  await app.waitFor("label:Tabler home");
  await app.waitFor("label:Kubai folder");
  await app.press("label:Use dark theme");
  await app.waitFor("label:Use light theme");
});
