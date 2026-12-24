import "./style.css";
import {
  ErrorState,
  I18nProvider,
  Skeleton,
  type ErrorStateBack,
  type ErrorStateKind,
} from "@rhodeve/rhei-ui";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { mountPage } from "./page";
import {
  Failed,
  readBriefs,
  readChange,
  readMe,
  type BriefList,
  type ChangeView,
  type Me,
} from "./web-api";
import { returnToApproval } from "./web-approve";
import { ChangePage } from "./web-change";
import { Briefs, Repositories, repositoryHref } from "./web-list";
import { TARGET } from "./web-target";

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

/** Who is signed on, as the header named them last: the next page has it before its own answer. */
const WHO = "canon.who";

function Frame({
  who,
  repository,
  children,
}: {
  who?: string;
  repository?: string;
  children: ReactNode;
}) {
  return (
    <I18nProvider locale="en-US">
      <div className="mx-auto flex max-w-5xl flex-col gap-6 px-margin py-4">
        <header className="flex flex-wrap items-center justify-between gap-2 text-xs [view-transition-name:header]">
          <nav aria-label="Breadcrumb" className="flex min-w-0 items-center gap-2 wrap-anywhere">
            <a className={`font-semibold ${TARGET}`} href="/web/">
              canon
            </a>
            {repository ? (
              <>
                <span aria-hidden="true" className="text-muted-foreground">
                  /
                </span>
                <a className={TARGET} href={repositoryHref(repository)}>
                  {repository}
                </a>
              </>
            ) : null}
          </nav>
          <span className="text-muted-foreground">{who}</span>
        </header>
        <main className="flex flex-col gap-4">{children}</main>
      </div>
    </I18nProvider>
  );
}

/**
 * The shape of the page that is coming, so that its content arrives where it is held. Drawn only for a wait of a
 * second or more: a page that comes sooner is not flashed through.
 */
function Loading({ route }: { route: Route }) {
  const [isLong, setLong] = useState(false);
  useEffect(() => {
    const wait = setTimeout(() => setLong(true), 1000);
    return () => clearTimeout(wait);
  }, []);
  if (!isLong) return null;
  return (
    <div role="status" aria-label="Loading" className="flex flex-col gap-4">
      <Skeleton className="h-7 w-2/3" />
      {route.page === "change" ? (
        <>
          <Skeleton className="h-5 w-1/2" />
          <Skeleton className="h-6 w-1/4" />
          {["w-full", "w-full", "w-5/6", "w-full", "w-2/3"].map((width, index) => (
            <Skeleton key={index} className={`h-5 ${width}`} />
          ))}
        </>
      ) : (
        <>
          <Skeleton className="h-16 w-full" />
          <Skeleton className="h-16 w-full" />
          <Skeleton className="h-16 w-full" />
        </>
      )}
    </div>
  );
}

const FAILURE_KINDS: Record<number, ErrorStateKind> = { 403: "forbidden", 404: "unknown-id" };

/** A page whose content the server did not give: what happened, and the way on. */
function Unreadable({ route, status, message }: { route: Route; status: number; message: string }) {
  const signedOut = status === 401;
  // what is not there, or not the person's to see, is left by way of the list above it
  const absent = status === 403 || status === 404;
  const noBrief = status === 404 && route.page === "change";
  let back: ErrorStateBack | undefined;
  if (absent && route.page === "change")
    back = { href: repositoryHref(route.repository), label: "All briefs" };
  else if (absent && route.page === "briefs") back = { href: "/web/", label: "All repositories" };
  return (
    <ErrorState
      size="page"
      kind={FAILURE_KINDS[status] ?? "failed"}
      title={signedOut ? message : noBrief ? "There is no such brief" : undefined}
      description={noBrief ? "It may have been renamed or removed." : undefined}
      details={signedOut ? undefined : { message }}
      back={back}
      onRetry={() => window.location.reload()}
      retryLabel={signedOut ? "Sign in" : "Reload"}
    />
  );
}

/** `change` as it stands once `by`'s approval is recorded. */
function approvedBy(change: ChangeView, by: string): ChangeView {
  return {
    ...change,
    status: "approved",
    approval: { state: "present", approver: by, current: true },
  };
}

function Web({ route }: { route: Route }) {
  const [me, setMe] = useState<Me>();
  const [content, setContent] = useState<Content>();
  const [failure, setFailure] = useState<{ status: number; message: string }>();

  useEffect(() => {
    void Promise.all([readMe(), read(route)]).then(
      ([who, page]) => {
        sessionStorage.setItem(WHO, who.email ?? who.name);
        setMe(who);
        setContent(page);
      },
      (error: unknown) =>
        setFailure({
          status: error instanceof Failed ? error.status : 0,
          message: error instanceof Error ? error.message : String(error),
        }),
    );
  }, [route]);

  // the approval is recorded: the page is read again, and says it is approved even when that fails
  const onApproved = useCallback(async () => {
    if (route.page !== "change" || !me) return;
    try {
      const change = await readChange(route.repository, route.change, false);
      setContent({ page: "change", repository: route.repository, change });
    } catch (error) {
      setContent((held) =>
        held?.page === "change" ? { ...held, change: approvedBy(held.change, me.name) } : held,
      );
      throw error;
    }
  }, [route, me]);

  useEffect(() => {
    if (content) document.body.dataset.status = "ready";
    else if (failure) document.body.dataset.status = "error";
    if (content?.page === "change")
      document.title = `${content.change.title ?? content.change.change} · canon`;
  }, [content, failure]);
  const arrived = content !== undefined;
  useEffect(() => {
    if (arrived) returnToApproval();
  }, [arrived]);

  let page: ReactNode = <Loading route={route} />;
  if (failure) page = <Unreadable route={route} {...failure} />;
  else if (content && me) {
    if (content.page === "home") page = <Repositories repositories={me.repositories} />;
    else if (content.page === "briefs")
      page = <Briefs repository={content.repository} me={me} list={content.list} />;
    else if (content.page === "change")
      page = (
        <ChangePage
          repository={content.repository}
          me={me}
          change={content.change}
          onApproved={onApproved}
        />
      );
    else page = <ErrorState size="page" kind="not-found" />;
  }

  return (
    <Frame
      who={me ? (me.email ?? me.name) : (sessionStorage.getItem(WHO) ?? undefined)}
      repository={route.page === "home" || route.page === "none" ? undefined : route.repository}
    >
      {page}
    </Frame>
  );
}

mountPage(<Web route={routeOf(window.location.pathname)} />);
