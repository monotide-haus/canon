import { Button, cn, Collapsible, CollapsibleContent, DisclosureChevron } from "@rhodeve/rhei-ui";
import { useState } from "react";
import { TARGET } from "./web-target";
import type { Medium } from "./web-view";

/** How many a part shows before it folds the rest away. */
const SHOWN = 4;

/** One picture or video in place. Its frame has its size before the file comes, so nothing on the page moves: the picture
 * fades in where it stands, and what says that it cannot be shown fades in over it. */
function Framed({ medium }: { medium: Medium }) {
  const [state, setState] = useState<"waits" | "shown" | "broken">("waits");
  const isBroken = state === "broken";
  const { kind, name, href, note } = medium;
  return (
    <figure data-medium={kind} className="flex min-w-0 flex-col gap-1">
      <div className="grid aspect-video grid-cols-1 grid-rows-1 overflow-hidden rounded-md bg-muted *:col-start-1 *:row-start-1 *:transition-[opacity,visibility] *:duration-(--motion-fade)">
        {kind === "video" ? (
          // a phone paints no picture of a video before it plays, except of the moment the address names
          <video
            src={`${href}#t=0.1`}
            aria-label={name}
            controls
            playsInline
            preload="metadata"
            className={cn("size-full min-h-0 object-contain", isBroken && "invisible opacity-0")}
            onError={() => setState("broken")}
          />
        ) : (
          <img
            src={href}
            alt={name}
            loading="lazy"
            decoding="async"
            className={cn(
              "size-full min-h-0 object-contain",
              state !== "shown" && "opacity-0",
              isBroken && "invisible",
            )}
            onLoad={() => setState("shown")}
            onError={() => setState("broken")}
          />
        )}
        <p
          className={cn(
            "self-center p-3 text-center text-sm text-muted-foreground",
            !isBroken && "invisible opacity-0",
          )}
        >
          {`This ${kind} cannot be shown here.`}
        </p>
      </div>
      <figcaption className="text-xs text-muted-foreground wrap-anywhere">
        <a className={`text-foreground underline underline-offset-2 ${TARGET}`} href={href}>
          {name}
        </a>
        {note ? ` · ${note}` : ""}
      </figcaption>
    </figure>
  );
}

function Grid({ media }: { media: Medium[] }) {
  return (
    <div className="@container">
      <div className="grid gap-4 @md:grid-cols-2">
        {media.map((medium) => (
          <Framed key={medium.href} medium={medium} />
        ))}
      </div>
    </div>
  );
}

/** The pictures and videos of one part of a change; nothing where it has none. */
export function Gallery({ media }: { media: Medium[] }) {
  if (media.length === 0) return null;
  const more = media.slice(SHOWN);
  return (
    <div className="flex flex-col gap-2 pb-3">
      <Grid media={media.slice(0, SHOWN)} />
      {more.length > 0 ? (
        <Collapsible>
          <Button slot="trigger" variant="ghost" size="sm" className="-ms-2">
            {`${more.length} more`}
            <DisclosureChevron className="size-3" />
          </Button>
          <CollapsibleContent>
            <div className="pt-2">
              <Grid media={more} />
            </div>
          </CollapsibleContent>
        </Collapsible>
      ) : null}
    </div>
  );
}
