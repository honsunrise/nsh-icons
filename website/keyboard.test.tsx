import { expect, open, test } from "nsh/test";

test("Sidebar arrows move focus and Enter switches the icon set", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");
  await app.keyboard.press("tab"); // Semantic Icons sidebar entry
  await app.keyboard.press("tab"); // Motion filter tabs (All / Animated / Static)
  await app.keyboard.press("tab"); // License tier filter
  await app.keyboard.press("tab"); // First navigation row (Kubai in Recommended)
  await app.keyboard.press("down");
  await app.keyboard.press("enter");
  await app.waitFor("label:Kubai Duotone icon, folder");
  await app.keyboard.press("up");
  await app.keyboard.press("enter");
  await app.waitFor("label:Kubai icon, folder");
});

test("Single global search finds icons across sets and lets users switch sets", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");
  // Global search box is the only search input (no redundant sidebar set-search input)
  await app.waitFor("id:set-search-input", { state: "gone" });
  await app.type("id:search-input", "folder");
  // Desktop uses the left sidebar for matching sets rather than a duplicate top bar
  await app.waitFor("id:search-sets-bar", { state: "gone" });
  await app.waitFor("text:/\\d+ matching sets/");
  await app.waitFor("text:Recommended");
  await app.waitFor("text:More sets");
  await app.waitFor("id:search-set-row-vscode-icons");
  // Switching to a matching set from sidebar search results preserves the active search query
  await app.press("id:search-set-row-vscode-icons");
  await app.waitFor("label:VSCode Icons icon, default-folder");
  await app.waitFor("id:search-sets-bar", { state: "gone" });
  // Query matching only non-recommended sets omits Recommended and shows Matching sets
  await app.press("id:search-clear");
  await app.waitFor("id:search-clear", { state: "gone" });
  await app.type("id:search-input", "vscode-icons");
  await app.waitFor("text:Matching sets");
  await app.waitFor("text:Recommended", { state: "gone" });
  await app.waitFor("id:search-set-row-vscode-icons");
  // Clear search restores full set navigation
  await app.press("id:search-clear");
  await app.waitFor("text:267 sets shown");
  await app.waitFor("text:Recommended");
});

test("Inspector shows Install above Code, style controls, license sheets, and keyboard stepping", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");
  await app.waitFor("id:theme-toggle");
  await app.waitFor("id:theme-light");
  await app.waitFor("id:theme-system");
  await app.waitFor("id:theme-dark");
  await app.press("id:theme-dark");
  await app.press("id:theme-light");
  await app.press("id:theme-system");
  await app.press("label:Dark");
  await app.press("label:Light");
  await app.press("label:System");

  // Open in-app License Reader directly from the masthead license chip
  await app.press("id:masthead-license");
  await app.waitFor("id:license-reader");
  await app.waitFor("Verbatim upstream license");
  await app.press("label:Close license reader");
  await app.waitFor("id:license-reader", { state: "gone" });

  // Open in-app License policy & tiers overview from sidebar footer
  await app.press("id:open-license-policy");
  await app.waitFor("Wrapper code vs. icon artwork");
  await app.press("label:Close license reader");
  await app.waitFor("id:license-reader", { state: "gone" });

  await app.press("label:Select icon set Lucide (nsh-icons-lucide)");
  await app.waitFor("label:Lucide icon, folder");
  await app.press("label:Lucide icon, folder");
  await app.waitFor("id:detail");
  // Standalone Install section is visible directly above Code without switching tabs
  await app.waitFor("id:install-section");
  await app.waitFor("id:copy-install-snippet");
  await app.waitFor("Copy TSX");
  await app.press("label:Stroke width 2.5");
  // Enter arbitrary decimal size and stroke width via the inline metric inputs
  await app.clear("id:size-input");
  await app.type("id:size-input", "24.5\n");
  await app.clear("id:stroke-input");
  await app.type("id:stroke-input", "1.73\n");
  await app.waitFor("text:/size=\\{24\\.5\\}/");
  await app.waitFor("text:/strokeWidth=\\{1\\.73\\}/");
  // Enter an arbitrary custom hex color and verify live readout, popover picker, and TSX/Rust snippets
  await app.type("id:custom-color-input", "#ff5500");
  await app.waitFor("text:Custom  #ff5500");
  await app.press("id:custom-color-trigger");
  await app.waitFor("id:custom-color-picker");
  await app.keyboard.press("escape");
  await app.waitFor("id:custom-color-picker", { state: "gone" });
  await app.press("label:Show Rust snippet");
  await app.waitFor("Copy Rust");
  await app.waitFor("text:/icon_with_stroke/");
  await app.waitFor("text:/1\\.73/");
  await app.waitFor("text:/px\\(24\\.5\\)/");
  await app.press("label:Show TSX snippet");
  await app.waitFor("Copy TSX");
  await app.press("id:inspector-license");
  await app.waitFor("id:license-reader");
  await app.waitFor("Verbatim upstream license");
  await app.press("label:Close license reader");
  await app.waitFor("id:license-reader", { state: "gone" });
  // Closing the license reader returns to the docked specimen inspector
  await app.waitFor("id:detail");

  // Switch directly to another icon in the grid without closing the docked inspector
  await app.press("label:Lucide icon, a-arrow-down");
  await app.waitFor("text:a-arrow-down");
  // Step forward and backward via header buttons and arrow keys, then close with Escape
  await app.press("id:inspector-next");
  await app.waitFor("text:a-arrow-up");
  await app.press("id:inspector-prev");
  await app.waitFor("text:a-arrow-down");
  await app.keyboard.press("right");
  await app.waitFor("text:a-arrow-up");
  await app.keyboard.press("left");
  await app.waitFor("text:a-arrow-down");
  await app.keyboard.press("escape");
  await app.waitFor("id:detail", { state: "gone" });
});

test("Motion filter and animated collections expose playback controls and timeline scrubber", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");

  // Icon-level Motion filter separates animated icons from static ones even inside mixed sets
  await app.press("label:Filter icons: Animated");
  await app.waitFor("text:13 sets with animated icons");
  await app.waitFor("label:Kubai icon, folder");
  // Mixed collection (EOS Icons) shows only its 10 animated icons under Animated filter
  await app.press("label:Select icon set EOS Icons (nsh-icons-eos-icons · animated)");
  await app.waitFor("text:10 animated");
  // Switch to Kubai Duotone and verify timeline scrubber, repeat mode, speed, and frame range
  await app.press("label:Select icon set Kubai Duotone (nsh-icons-kubai/duotone)");
  await app.waitFor("label:Kubai Duotone icon, folder");
  await app.press("label:Kubai Duotone icon, folder");
  await app.waitFor("id:detail");
  await app.press("text:Animation");
  await app.waitFor("id:preview-timeline");
  await app.waitFor("id:preview-scrubber");
  await app.waitFor("id:repeat-mode-control");
  await app.waitFor("id:speed-control");
  await app.waitFor("id:frame-range-slider");
  // Switch repeat mode & playback speed and verify play/pause button responds
  await app.press("label:Loop playback continuously");
  await app.press("label:Playback speed 2×");
  await app.press("id:preview-replay");
  await app.press("label:Close icon details");
  await app.waitFor("id:detail", { state: "gone" });

  // Verify non-Kubai animated publisher collections expose playback timeline & controls
  await app.press("label:Select icon set Lucide Animated (nsh-icons-lucide-animated · animated)");
  await app.waitFor("label:Lucide Animated icon, a-arrow-down");
  await app.press("label:Lucide Animated icon, a-arrow-down");
  await app.waitFor("id:detail");
  await app.waitFor("id:preview-timeline");
  await app.waitFor("id:preview-scrubber");
  await app.press("label:Close icon details");
  await app.waitFor("id:detail", { state: "gone" });

  // Verify SVG Spinners loads cleanly with timeline controls
  await app.press("label:Select icon set SVG Spinners (nsh-icons-svg-spinners · animated)");
  await app.waitFor("label:SVG Spinners icon, clock");
  await app.press("label:SVG Spinners icon, clock");
  await app.waitFor("id:detail");
  await app.waitFor("id:preview-timeline");
  await app.waitFor("id:preview-scrubber");
  await app.press("label:Close icon details");
  await app.waitFor("id:detail", { state: "gone" });

  // Restore All icons filter
  await app.press("label:Filter icons: All");
  await app.waitFor("text:267 sets shown");
});

test("Kubai Line Style Engine switches presets, splits axes, and updates TSX and Rust snippets", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");
  await app.press("label:Select icon set Kubai Line (nsh-icons-kubai/line)");
  await app.waitFor("label:Kubai Line icon, folder");
  await app.waitFor("id:masthead-line-style-bar");
  await app.press("label:Kubai Line icon, folder");
  await app.waitFor("id:detail");
  await app.waitFor("id:line-shape-control");
  await app.press("id:detail-line-variant-duo");
  await app.press("label:Stroke width 1.5");
  await app.press("id:line-preset-crisp");
  await app.waitFor("text:/shape=\"crisp\"/");
  await app.press("label:Show Rust snippet");
  await app.waitFor("text:/LineShape::CRISP/");
  await app.press("id:line-shape-apart-toggle");
  await app.waitFor("id:line-shape-axes");
  await app.press("id:line-axis-cap-flat");
  await app.waitFor("text:/LineShape::new\\(0\\.6, 0\\.0, 0\\.0, LineCap::Flat\\)/");
  await app.press("label:Show TSX snippet");
  await app.waitFor("text:/corners=\\{60\\}/");
  await app.waitFor("text:/lineEnds=\"flat\"/");
  await app.press("id:line-shape-apart-toggle");
  await app.waitFor("id:line-shape-axes", { state: "gone" });
  await app.press("id:line-preset-round");
  await app.press("text:Animation");
  await app.waitFor("id:preview-timeline");
  await app.press("label:Close icon details");
  await app.waitFor("id:detail", { state: "gone" });
  await app.waitFor("id:masthead-line-style-bar");
});

test("Kubai Line masthead presets, open inspector search shrink, and set switch stay clean", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");
  await app.press("label:Select icon set Kubai Line (nsh-icons-kubai/line)");
  await app.waitFor("label:Kubai Line icon, folder");
  await app.waitFor("id:masthead-line-style-bar");

  // Exercise masthead style presets, inspector open + search shrink + set switch without disposed-cell panics
  await app.press("id:masthead-line-preset-crisp");
  await app.press("id:masthead-line-preset-sharp");
  await app.press("label:Kubai Line icon, folder");
  await app.waitFor("id:detail");
  await app.waitFor("id:install-section");
  await app.type("id:search-input", "folder");
  await app.waitUntil(() => app.value("id:search-input") === "folder");
  await app.waitFor("text:/\\d+ matching sets/");
  await app.waitFor("text:More sets");
  await app.waitFor("id:search-set-row-lucide");
  await app.press("id:search-set-row-lucide");
  try {
    await app.waitFor("id:detail", { state: "gone" });
  } catch (err) {
    console.error("DIAG_VAL:", JSON.stringify(app.value("id:search-input")));
    console.error("DIAG_LUCIDE_LAYOUT:", JSON.stringify(app.layout("id:search-set-row-lucide")));
    console.error("DIAG_DOCK_LAYOUT:", JSON.stringify(app.layout("id:inspector-dock-shell")));
    console.error("DIAG_TAIL_TEXTS:", JSON.stringify(app.texts().slice(-30)));
    throw err;
  }
  await app.waitFor("label:Lucide icon, folder");
  await app.press("id:search-clear");
  await app.waitFor("text:Recommended");
});

test("Editing the search dismisses the stale Undo toast", async () => {
  const app = await open(".", {
    platform: "macos",
    width: 1440,
    height: 900,
    clock: {},
  });
  await app.waitFor("label:Kubai icon, folder");
  await app.type("id:search-input", "qwertyuiopasdfgh");
  await app.waitFor("id:empty-state");
  await app.clock!.runFor(300);
  await app.press("text:Clear search");
  await app.clock!.runFor(200);
  await app.waitFor("text:Search cleared");
  await app.type("id:search-input", "folder");
  await app.waitFor("text:Search cleared", { state: "gone", timeout: 1000 });
});

test("Narrow viewport falls back to modal inspector sheet and mobile top bar stays usable", async () => {
  const app = await open(".", { platform: "macos", width: 640, height: 900 });
  await app.waitFor("label:Kubai icon, abacus");
  await app.press("label:Kubai icon, abacus");
  await app.waitFor("id:detail");
  await app.press("id:inspector-next");
  await app.waitFor("text:accessibility");
  await app.press("id:inspector-prev");
  await app.waitFor("text:abacus");
  await app.press("label:Close icon details");
  await app.waitFor("id:detail", { state: "gone" });

  const dockedNarrow = await open(".", { platform: "macos", width: 1024, height: 900 });
  await dockedNarrow.waitFor("label:Kubai icon, folder");
  await dockedNarrow.press("label:Kubai icon, folder");
  await dockedNarrow.waitFor("id:inspector-dock");
  await dockedNarrow.waitFor("id:detail");
  await dockedNarrow.type("id:search-input", "arrow");
  await dockedNarrow.waitFor("id:inspector-dock");
  await dockedNarrow.waitFor("id:search-sets-bar", { state: "gone" });
  await dockedNarrow.waitFor("id:search-clear");
  await dockedNarrow.press("id:search-clear");
  await dockedNarrow.waitFor("id:inspector-dock");

  const mobile = await open(".", { platform: "macos", width: 375, height: 812 });
  await mobile.waitFor("id:global-bar");
  await mobile.waitFor("id:open-icon-sets");
  await mobile.waitFor("id:search-input");
  await mobile.type("id:search-input", "folder");
  await mobile.waitFor("id:search-sets-bar", { state: "gone" });
  await mobile.waitFor("id:search-sets-count");
  await mobile.press("id:open-icon-sets");
  await mobile.waitFor("id:search-set-row-vscode-icons");
  await mobile.press("id:search-set-row-vscode-icons");
  await mobile.waitFor("label:VSCode Icons icon, default-folder");
});

test("Language selector switches UI copy reactively across locales and preserves inspector state", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("id:global-bar");
  await app.waitFor("id:language-toggle");
  await app.waitFor("id:footer-nsh-link");
  await app.waitFor("id:footer-github-link");
  await app.waitFor("text:NSH Icons");
  await app.waitFor("text:Built with");

  // Open inspector and select Blue preset color to verify language switches preserve
  // the inspector without remounting and localize preset color names.
  await app.press("label:Kubai icon, folder");
  await app.waitFor("id:detail");
  await app.press("label:Blue ink #2563eb");
  await app.waitFor("text:Blue  #2563eb");

  await app.press("id:language-toggle");
  await app.waitFor("text:简体中文");
  await app.press("text:简体中文");
  await app.waitFor("id:detail");
  await app.waitFor("text:蓝色  #2563eb");
  await app.waitFor("text:推荐图标库");
  await app.waitFor("text:基于");
  await app.waitFor("text:许可协议");

  await app.press("id:language-toggle");
  await app.waitFor("text:繁體中文");
  await app.press("text:繁體中文");
  await app.waitFor("text:推薦圖示庫");

  await app.press("id:language-toggle");
  await app.waitFor("text:日本語");
  await app.press("text:日本語");
  await app.waitFor("text:おすすめ");
  await app.waitFor("text:ライセンス");

  await app.press("id:language-toggle");
  await app.waitFor("text:العربية");
  await app.press("text:العربية");
  await app.waitFor("text:التراخيص");

  await app.press("id:language-toggle");
  await app.waitFor("text:English");
  await app.press("text:English");
  await app.waitFor("text:Recommended");
  await app.waitFor("text:Built with");
  await app.waitFor("text:Blue  #2563eb");
});

test("Standard Icons playground switches static sets live, tunes Kubai Line style engine, and updates TSX/Rust usage", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");
  await app.press("id:semantic-toggle");
  await app.waitFor("id:semantic-view");
  await app.waitFor("id:semantic-live-demo");
  await app.waitFor("id:semantic-comparison");
  await app.waitFor("id:semantic-explorer");
  await app.waitFor("text:243 icons");

  // Default set is Kubai Line: style engine panel is visible and interactive
  await app.waitFor("id:semantic-kubai-line-style-panel");
  await app.waitFor("id:demo-studio-window");
  await app.waitFor("id:demo-pane-studio");
  await app.press("id:demo-studio-rocket");
  await app.waitFor("text:v2.4.2");
  await app.waitFor("text:SemanticIcon::Rocket  ·  \"rocket\"");
  await app.press("id:demo-studio-bug");
  await app.waitFor("text:2 open issues");
  await app.press("id:demo-toggle-privacy");
  await app.waitFor("text:v•.•.•");
  await app.press("id:demo-toggle-privacy");
  await app.waitFor("text:v2.4.2");
  await app.press("id:demo-media-play");
  await app.waitFor("text:Playing · Synth Pulse");
  await app.press("id:demo-tab-files");
  await app.waitFor("id:demo-pane-files");
  await app.press("id:demo-tab-inbox");
  await app.waitFor("id:demo-pane-inbox");
  await app.press("id:demo-tab-store");
  await app.waitFor("id:demo-pane-store");
  await app.press("id:demo-store-add");
  await app.waitFor("text:3 items · $107");
  await app.press("id:demo-tab-studio");
  await app.waitFor("id:demo-pane-studio");

  await app.press("id:line-preset-sharp");
  await app.press("id:line-preset-round");

  // Switch across Kubai, Kubai Duotone, Lucide, Tabler and verify style controls & code snippets
  await app.press("id:semantic-set-kubai");
  await app.waitFor("id:semantic-kubai-variant-panel");
  await app.waitFor("text:/setIconSet\\(\"kubai\"\\)/");
  await app.press("id:semantic-set-kubai-duotone");
  await app.waitFor("text:/setIconSet\\(\"kubai-duotone\"\\)/");
  await app.press("id:semantic-set-lucide");
  await app.waitFor("text:/setIconSet\\(\"lucide\"\\)/");
  await app.press("id:semantic-tab-rust");
  await app.waitFor("text:/IconSet::Lucide/");
  await app.press("id:semantic-set-tabler");
  await app.waitFor("text:/IconSet::Tabler/");
  await app.press("id:semantic-set-energy-icons");
  await app.waitFor("text:/IconSet::EnergyIcons/");
  await app.press("id:semantic-set-boxicons");
  await app.waitFor("text:/IconSet::Boxicons/");
  await app.press("id:semantic-set-withicons-clay");
  await app.waitFor("text:/IconSet::WithiconsClay/");
  await app.press("id:semantic-set-withicons-glass");
  await app.waitFor("text:/IconSet::WithiconsGlass/");

  // Filter explorer by category and select an icon to update the comparison badge
  await app.press("id:semantic-cat-navigation");
  await app.press("id:semantic-icon-home");
  await app.waitFor("text:SemanticIcon::Home  ·  \"home\"");
});

test("Standard Icons animated mode switches curated animated sets, toggles play-all, and returns to gallery", async () => {
  const app = await open(".", { platform: "macos", width: 1440, height: 900 });
  await app.waitFor("label:Kubai icon, folder");
  await app.press("id:semantic-toggle");
  await app.waitFor("id:semantic-view");

  await app.press("id:semantic-cat-navigation");
  await app.press("id:semantic-icon-home");
  await app.waitFor("text:SemanticIcon::Home  ·  \"home\"");

  // Switch to Animated Standard Icons mode (5 curated animated sets)
  await app.press("id:semantic-mode-animated");
  await app.waitFor("text:AnimatedSemanticIcon::Home  ·  \"home\"");
  await app.waitFor("id:semantic-kubai-line-style-panel");
  await app.press("id:semantic-tab-rust");
  await app.press("id:semantic-anim-set-kubai");
  await app.waitFor("text:/AnimatedIconSet::Kubai/");
  await app.press("id:semantic-anim-set-kubai-duotone");
  await app.waitFor("text:/AnimatedIconSet::KubaiDuotone/");
  await app.press("id:semantic-anim-set-animateicons");
  await app.waitFor("text:/AnimatedIconSet::AnimateIcons/");
  await app.press("id:semantic-tab-tsx");
  await app.waitFor("text:/setAnimatedIconSet\\(\"animateicons\"\\)/");
  await app.press("id:semantic-anim-set-heroicons-animated");
  await app.waitFor("text:/setAnimatedIconSet\\(\"heroicons-animated\"\\)/");
  await app.press("id:semantic-play-all");
  await app.press("id:semantic-play-all");
  await app.press("id:semantic-mode-static");

  // Clicking any icon set row in the left sidebar exits Standard Icons cleanly
  await app.press("id:set-row-lucide");
  await app.waitFor("id:semantic-view", { state: "gone" });
  await app.waitFor("label:Lucide icon, folder");
  // Re-open Standard Icons and return via the Back button
  await app.press("id:semantic-toggle");
  await app.waitFor("id:semantic-view");
  await app.press("id:semantic-back");
  await app.waitFor("id:semantic-view", { state: "gone" });
  await app.waitFor("label:Lucide icon, folder");
});

test("System appearance follows OS color scheme on startup and live changes", async () => {
  const app = await open(".", {
    platform: "macos",
    width: 1440,
    height: 900,
    colorScheme: "dark",
  });
  await app.waitFor("id:workbench");
  const darkBg = (await app.viewStyle("id:workbench")).backgroundColor;
  expect(darkBg).toEqual("#101011ff");

  // Switching to explicit Light overrides dark OS
  await app.press("id:theme-light");
  await app.waitUntil(
    async () => (await app.viewStyle("id:workbench")).backgroundColor === "#ffffffff",
  );
  const lightBg = (await app.viewStyle("id:workbench")).backgroundColor;

  // Returning to System restores OS dark mode
  await app.press("id:theme-system");
  await app.waitUntil(
    async () => (await app.viewStyle("id:workbench")).backgroundColor === darkBg,
  );

  // Live OS color scheme change updates the page while on System
  await app.setColorScheme("light");
  await app.waitUntil(
    async () => (await app.viewStyle("id:workbench")).backgroundColor === lightBg,
  );
  await app.setColorScheme("dark");
  await app.waitUntil(
    async () => (await app.viewStyle("id:workbench")).backgroundColor === darkBg,
  );

  // Explicit Dark ignores OS switch back to light until System is selected again
  await app.press("id:theme-dark");
  await app.setColorScheme("light");
  expect((await app.viewStyle("id:workbench")).backgroundColor).toEqual(darkBg);
  await app.press("id:theme-system");
  await app.waitUntil(
    async () => (await app.viewStyle("id:workbench")).backgroundColor === lightBg,
  );
});
