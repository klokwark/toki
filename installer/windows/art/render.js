// Renders art.html into the PNGs the Windows installer uses (installer/windows/euphonia.iss).
// Usage: node installer/windows/art/render.js   (needs Playwright + Chromium)
//
// Several sizes per image: Inno Setup picks the one closest to the wizard's size at the
// user's DPI (100% ... 250%), so the art stays sharp on HiDPI screens.
const path = require("path");
const { chromium } = require("playwright");

const SCENES = [
  // scene, CSS size, device scale factors -> output files
  { scene: "back", w: 596, h: 432, scales: [1, 5 / 3, 2.5], name: (s) => `back-${Math.round(596 * s)}.png`, transparent: false },
  { scene: "side", w: 202, h: 386, scales: [1, 5 / 3, 2.65], name: (s) => `side-${Math.round(202 * s)}.png`, transparent: false },
  { scene: "small", w: 58, h: 58, scales: [1, 5 / 3, 2.75], name: (s) => `small-${Math.round(58 * s)}.png`, transparent: true },
];

// MSIX (Microsoft Store) logos: nominal size + .scale-200, written to ../msix/Assets/.
const MSIX = [
  { scene: "icon", name: "Square44x44Logo", w: 44, h: 44, transparent: true },
  { scene: "icon", name: "Square150x150Logo", w: 150, h: 150, transparent: true },
  { scene: "icon", name: "StoreLogo", w: 50, h: 50, transparent: true },
  { scene: "wide", name: "Wide310x150Logo", w: 310, h: 150, transparent: false },
];
for (const m of MSIX) {
  SCENES.push({ ...m, scales: [1, 2], dir: path.join(__dirname, "..", "msix", "Assets"), name: (s) => (s === 1 ? `${m.name}.png` : `${m.name}.scale-200.png`) });
}

(async () => {
  const browser = await chromium.launch();
  for (const sc of SCENES) {
    for (const s of sc.scales) {
      const page = await browser.newPage({ viewport: { width: sc.w, height: sc.h }, deviceScaleFactor: s });
      await page.goto("file://" + path.join(__dirname, "art.html") + "?scene=" + sc.scene);
      await page.evaluate(() => document.fonts.ready);
      await page.waitForTimeout(200);
      const out = path.join(sc.dir || __dirname, sc.name(s));
      require("fs").mkdirSync(path.dirname(out), { recursive: true });
      await page.screenshot({ path: out, omitBackground: sc.transparent, clip: { x: 0, y: 0, width: sc.w, height: sc.h } });
      // Smaller installer: quantise the big opaque images when pngquant is installed.
      if (!sc.transparent) {
        try { require("child_process").execFileSync("pngquant", ["--quality", "80-95", "--speed", "1", "--strip", "--force", "--output", out, out]); } catch (e) { /* not installed: keep the full PNG */ }
      }
      console.log("wrote", path.relative(process.cwd(), out));
      await page.close();
    }
  }
  await browser.close();
})();
