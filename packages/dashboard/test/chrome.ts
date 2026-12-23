import { existsSync } from "node:fs";
import puppeteer, { type Browser } from "puppeteer-core";

/** A headless Chrome from `PUPPETEER_EXECUTABLE_PATH` or a standard path, with every host but localhost closed. */
export function launchChrome(): Promise<Browser> {
  const executablePath = [
    process.env.PUPPETEER_EXECUTABLE_PATH,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ]
    .filter((candidate): candidate is string => Boolean(candidate))
    .find((candidate) => existsSync(candidate));
  if (!executablePath)
    throw new Error("no Chrome/Chromium executable found; set PUPPETEER_EXECUTABLE_PATH");
  return puppeteer.launch({
    executablePath,
    headless: true,
    args: [
      "--no-sandbox",
      "--disable-gpu",
      "--proxy-server=http://127.0.0.1:1",
      "--proxy-bypass-list=127.0.0.1,localhost",
    ],
  });
}
