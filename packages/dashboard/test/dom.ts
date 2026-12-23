import { GlobalRegistrator } from "@happy-dom/global-registrator";

/**
 * A document for a test that draws a component. Import it before React.
 *
 * Bun runs every test file on one global object, in the order the folder lists them, so what is registered here stays
 * for the files after it. `Bun.serve` answers with Bun's own `Response` only: the network's globals stay Bun's, or the
 * browser tests that come later get no page.
 */
if (!GlobalRegistrator.isRegistered) {
  const { AbortController, AbortSignal, Blob, fetch, File, FormData, Headers, Request, Response } =
    globalThis;
  const { ReadableStream, TransformStream, URL, URLSearchParams, WebSocket, WritableStream } =
    globalThis;
  GlobalRegistrator.register({ url: "http://127.0.0.1/" });
  Object.assign(globalThis, {
    AbortController,
    AbortSignal,
    Blob,
    fetch,
    File,
    FormData,
    Headers,
    ReadableStream,
    Request,
    Response,
    TransformStream,
    URL,
    URLSearchParams,
    WebSocket,
    WritableStream,
  });
}
