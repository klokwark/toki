// Renders branding/devlog/cover.html to branding/devlog/toki-devlog-cover.png (1920x1080).
// Usage: node branding/devlog/render.js
const path = require("path");
const { chromium } = require("playwright");

(async () => {
  const browser = await chromium.launch();
  const page = await browser.newPage({ viewport: { width: 1920, height: 1080 }, deviceScaleFactor: 1 });
  await page.goto("file://" + path.join(__dirname, "cover.html"));
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(300);
  await page.screenshot({ path: path.join(__dirname, "toki-devlog-cover.png") });
  await browser.close();
})();
