import { InlineAlert, Swap } from "@rhodeve/rhei-ui";
import { useEffect, useState } from "react";
import { BriefsPage, type ApiError, type BriefsData } from "./briefs-page";
import { mountPage, PageFrame } from "./page";

type Loaded = { data: BriefsData } | { failure: string };

async function load(): Promise<Loaded> {
  try {
    const response = await fetch("/api/briefs", { headers: { accept: "application/json" } });
    const json = (await response.json()) as {
      data?: Pick<BriefsData, "briefs" | "unreadable"> & Partial<BriefsData>;
    } & Partial<ApiError>;
    if (!response.ok || !json.data)
      throw new Error(
        json.error
          ? `${json.error.code}: ${json.error.message}`
          : `the server answered ${response.status}`,
      );
    const { relayed = [], delegated = [] } = json.data;
    return { data: { ...json.data, relayed, delegated } };
  } catch (error) {
    return { failure: error instanceof Error ? error.message : String(error) };
  }
}

/** One request a visit. */
const answer = load();

function Briefs() {
  const [loaded, setLoaded] = useState<Loaded | null>(null);
  useEffect(() => {
    void answer.then(setLoaded);
  }, []);
  // Once what was loaded is drawn, the page has settled.
  useEffect(() => {
    if (loaded) document.body.dataset.status = "data" in loaded ? "ready" : "error";
  }, [loaded]);

  return (
    <PageFrame current="briefs">
      <main aria-busy={!loaded || undefined}>
        <Swap
          // Nothing stands below: the box is as tall as the briefs at once, and a link of the list finds its card.
          fill
          view={!loaded ? "loading" : "data" in loaded ? "ready" : "error"}
        >
          {!loaded ? (
            <p role="status" className="text-xs text-muted-foreground">
              Loading briefs…
            </p>
          ) : "data" in loaded ? (
            <BriefsPage data={loaded.data} />
          ) : (
            <InlineAlert
              tone="destructive"
              message={`Failed to load the briefs: ${loaded.failure}`}
              className="wrap-anywhere"
            />
          )}
        </Swap>
      </main>
    </PageFrame>
  );
}

mountPage(<Briefs />);
