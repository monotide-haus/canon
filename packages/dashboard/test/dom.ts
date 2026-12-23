import { GlobalRegistrator } from "@happy-dom/global-registrator";

/** A document for a test that draws a component. Import it before React. */
if (!GlobalRegistrator.isRegistered) GlobalRegistrator.register({ url: "http://127.0.0.1/" });
