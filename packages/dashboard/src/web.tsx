import "./style.css";
import { I18nProvider, InlineAlert } from "@rhodeve/rhei-ui";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { mountPage } from "./page";
import {
  readBriefs,
  readChange,
  readMe,
  type BriefList,
  type ChangeView,
  type Me,
} from "./web-api";
import { ChangePage } from "./web-change";
import { Briefs, Repositories, repositoryHref } from "./web-list";

// The server's pages under `/web/`: the repositories, the briefs of one, and one page per change.

type Route =
  | { page: "home" }
  | { page: "briefs"; repository: string }
  | { page: "change"; repository: string; change: string }
  | { page: "none" };

function routeOf(pathname: string): Route {
  const parts = pathname
    .replace(/^\/web\/?/, "")
    .split("/")
    .filter(Boolean)
    .map(decodeURIComponent);
  const [owner, name, changes, change] = parts;
  if (parts.length === 0) return { page: "home" };
  if (parts.length === 2) return { page: "briefs", repository: `${owner}/${name}` };
  if (parts.length === 4 && changes === "changes")
    return { page: "change", repository: `${owner}/${name}`, change: change! };
  return { page: "none" };
}

type Content =
  | { page: "home" }
  | { page: "briefs"; repository: string; list: BriefList }
  | { page: "change"; repository: string; change: ChangeView }
  | { page: "none" };

async function read(route: Route): Promise<Content> {
  if (route.page === "briefs") return { ...route, list: await readBriefs(route.repository) };
  if (route.page === "change")
    return {
      page: "change",
      repository: route.repository,
      change: await readChange(route.repository, route.change),
    };
  return route;
}

function Frame({
  me,
  repository,
  children,
}: {
  me?: Me;
  repository?: string;
  children: ReactNode;
}) {
  return (
    <I18nProvider locale="en-US">
      <div className="mx-auto flex max-w-5xl flex-col gap-6 px-margin py-4">
        <header className="flex flex-wrap items-center justify-between gap-2 text-xs">
          <nav aria-label="Breadcrumb" className="flex min-w-0 items-center gap-2 wrap-anywhere">
            <a className="font-semibold" href="/web/">
              canon
            </a>
            {repository ? (
              <>
                <span aria-hidden="true" className="text-muted-foreground">
                  /
                </span>
                <a href={repositoryHref(repository)}>{repository}</a>
              </>
            ) : null}
          </nav>
          {me ? <span className="text-muted-foreground">{me.email ?? me.name}</span> : null}
        </header>
        {children}
      </div>
    </I18nProvider>
  );
}

function Web({ route }: { route: Route }) {
  const [me, setMe] = useState<Me>();
  const [content, setContent] = useState<Content>();
  const [failure, setFailure] = useState("");

  const load = useCallback(async () => {
    try {
      const [who, page] = await Promise.all([readMe(), read(route)]);
      setMe(who);
      setContent(page);
      setFailure("");
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
    }
  }, [route]);

  useEffect(() => void load(), [load]);
  useEffect(() => {
    if (content) document.body.dataset.status = "ready";
    else if (failure) document.body.dataset.status = "error";
    if (content?.page === "change")
      document.title = `${content.change.title ?? content.change.change} · canon`;
  }, [content, failure]);

  let page: ReactNode = (
    <p role="status" className="text-xs text-muted-foreground">
      Loading…
    </p>
  );
  if (content && me) {
    if (content.page === "home") page = <Repositories repositories={me.repositories} />;
    else if (content.page === "briefs")
      page = <Briefs repository={content.repository} list={content.list} />;
    else if (content.page === "change")
      page = (
        <ChangePage
          repository={content.repository}
          me={me}
          change={content.change}
          onApproved={load}
        />
      );
    else page = <InlineAlert tone="error" message="There is no such page." />;
  }

  return (
    <Frame
      me={me}
      repository={route.page === "home" || route.page === "none" ? undefined : route.repository}
    >
      {failure ? <InlineAlert tone="error" message={failure} className="wrap-anywhere" /> : null}
      {failure && !content ? null : page}
    </Frame>
  );
}

mountPage(<Web route={routeOf(window.location.pathname)} />);
