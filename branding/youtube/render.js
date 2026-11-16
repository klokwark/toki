// Renders branding/youtube/banner.html to toki-youtube-banner.png (2560x1440) and guides.png
// (same with the safe area outlined). Usage: node branding/youtube/render.js
const path = require("path");
const { chromium } = require("playwright");

(async () => {
  const browser = await chromium.launch({ args: ["--allow-file-access-from-files"] });
  const page = await browser.newPage({ viewport: { width: 2560, height: 1440 }, deviceScaleFactor: 1 });
  for (const [q, out] of [["", "toki-youtube-banner.png"], ["?guides", "guides.png"]]) {
    await page.goto("file://" + path.join(__dirname, "banner.html") + q);
    await page.evaluate(() => document.fonts.ready);
    await page.waitForTimeout(300);
    await page.screenshot({ path: path.join(__dirname, out) });
  }
  await browser.close();
})();
