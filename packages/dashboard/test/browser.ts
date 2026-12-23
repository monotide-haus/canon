import { existsSync } from "node:fs";
import puppeteer, { type Browser } from "puppeteer-core";

function findChromeExecutable(): string {
  const candidates = [
    process.env.PUPPETEER_EXECUTABLE_PATH,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/google-chrome",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ].filter((candidate): candidate is string => Boolean(candidate));
  const found = candidates.find((candidate) => existsSync(candidate));
  if (!found) {
    throw new Error(
      "no Chrome/Chromium executable found for the browser tests; set PUPPETEER_EXECUTABLE_PATH",
    );
  }
  return found;
}

/** A browser that reaches this machine only: every other host routes through a closed port, so a stray request fails. */
export function launchBrowser(args: string[] = []): Promise<Browser> {
  return puppeteer.launch({
    executablePath: findChromeExecutable(),
    headless: true,
    args: [
      "--no-sandbox",
      "--disable-gpu",
      "--proxy-server=http://127.0.0.1:1",
      "--proxy-bypass-list=127.0.0.1,localhost",
      ...args,
    ],
  });
}
