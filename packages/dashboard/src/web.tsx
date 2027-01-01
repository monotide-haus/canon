import "./style.css";
import {
  ErrorState,
  I18nProvider,
  Presence,
  SegmentedNav,
  SegmentedNavLink,
  Skeleton,
  Swap,
  type ErrorStateBack,
  type ErrorStateKind,
} from "@rhodeve/rhei-ui";
import { useCallback, useEffect, useState, type ReactNode } from "react";
import { IN_ONE_CELL } from "./coming-going";
import { mountPage } from "./page";
import type { Section } from "./briefs-render";
import {
  Failed,
  openAgain,
  readBriefs,
  readChange,
  readMe,
  readPortfolioBoard,
  readRepoBoard,
  readScenarios,
  readSpec,
  readSpecs,
  type BriefList,
  type ChangeView,
  type Me,
  type PortfolioBoard,
  type RepoBoard,
  type ScenarioLedger,
  type SpecDetail,
  type SpecList,
} from "./web-api";
import { returnToApproval } from "./web-approve";
import { portfolioBoardHref, PortfolioBoardPage, repoBoardHref, RepoBoardPage } from "./web-board";
import { ChangePage } from "./web-change";
import { Briefs, Repositories, repositoryHref } from "./web-list";
import { scenariosHref, ScenariosPage } from "./web-scenarios";
import { SpecReader, specsHref, SpecsList } from "./web-specs";
import { TARGET } from "./web-target";

// The server's pages under `/web/`: repositories, briefs, specs, scenarios, and change or spec detail pages.

type Route =
  | { page: "home" }
  | { page: "portfolio-board" }
  | { page: "repo-board"; repository: string }
  | { page: "briefs"; repository: string }
  | { page: "change"; repository: string; change: string }
  | { page: "specs"; repository: string }
  | { page: "spec"; repository: string; id: string }
  | { page: "scenarios"; repository: string }
  | { page: "none" };

function routeOf(pathname: string): Route {
  const parts = pathname
    .replace(/^\/web\/?/, "")
    .split("/")
    .filter(Boolean)
    .map(decodeURIComponent);
  const [owner, name, section, item] = parts;
  if (parts.length === 0) return { page: "home" };
  if (parts.length === 1 && owner === "board") return { page: "portfolio-board" };
  if (parts.length === 2) return { page: "briefs", repository: `${owner}/${name}` };
  if (parts.length === 3 && section === "board")
    return { page: "repo-board", repository: `${owner}/${name}` };
  if (parts.length === 3 && section === "specs")
    return { page: "specs", repository: `${owner}/${name}` };
  if (parts.length === 3 && section === "scenarios")
    return { page: "scenarios", repository: `${owner}/${name}` };
  if (parts.length === 4 && section === "changes")
    return { page: "change", repository: `${owner}/${name}`, change: item! };
  if (parts.length === 4 && section === "specs")
    return { page: "spec", repository: `${owner}/${name}`, id: item! };
  return { page: "none" };
}

type Content =
  | { page: "home" }
  | { page: "portfolio-board"; board: PortfolioBoard }
  | { page: "repo-board"; repository: string; board: RepoBoard }
  | { page: "briefs"; repository: string; list: BriefList }
  | {
      page: "change";
      repository: string;
      change: ChangeView;
      /** The sections as read before, when this is a newer version asked for on the page. */
      before?: Section[];
      /** How often it was asked for: each is a page of its own, which crosses into its place. */
      reads?: number;
    }
  | { page: "specs"; repository: string; list: SpecList }
  | { page: "spec"; repository: string; spec: SpecDetail }
  | { page: "scenarios"; repository: string; ledger: ScenarioLedger }
  | { page: "none" };

async function read(route: Route): Promise<Content> {
  if (route.page === "portfolio-board") return { ...route, board: await readPortfolioBoard("7d") };
  if (route.page === "repo-board")
    return { ...route, board: await readRepoBoard(route.repository, "7d") };
  if (route.page === "briefs") return { ...route, list: await readBriefs(route.repository) };
  if (route.page === "specs") return { ...route, list: await readSpecs(route.repository) };
  if (route.page === "spec")
    return {
      page: "spec",
      repository: route.repository,
      spec: await readSpec(route.repository, route.id),
    };
  if (route.page === "scenarios")
    return { ...route, ledger: await readScenarios(route.repository) };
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

type RepoSection = "board" | "briefs" | "specs" | "scenarios";

function sectionOf(route: Route): RepoSection | undefined {
  if (route.page === "repo-board") return "board";
  if (route.page === "briefs" || route.page === "change") return "briefs";
  if (route.page === "specs" || route.page === "spec") return "specs";
  if (route.page === "scenarios") return "scenarios";
  return undefined;
}

function Frame({
  who,
  repository,
  section,
  isPortfolioBoard,
  view,
  children,
}: {
  who?: string;
  repository?: string;
  section?: RepoSection;
  isPortfolioBoard?: boolean;
  /** Which page `children` is: another one crosses into its place. */
  view: string;
  children: ReactNode;
}) {
  return (
    <I18nProvider locale="en-US">
      <div className="mx-auto flex max-w-5xl flex-col gap-6 px-margin py-4">
        {/* the first stop of the Tab key; it fades in where it stands and moves nothing */}
        <a
          href="#main"
          // Safari's Tab, as set out of the box, skips a link without a tabindex
          tabIndex={0}
          onClick={(event) => {
            event.preventDefault();
            document.getElementById("main")?.focus();
          }}
          className="sr-only z-50 rounded-md bg-background text-xs font-medium text-foreground opacity-0 ring-2 ring-ring transition-opacity duration-(--motion-fade) focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:px-3 focus:py-2 focus:opacity-100"
        >
          Skip to content
        </a>
        <header className="flex flex-col gap-3 text-xs [view-transition-name:header]">
          <div className="flex flex-wrap items-center justify-between gap-2">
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
              ) : isPortfolioBoard ? (
                <>
                  <span aria-hidden="true" className="text-muted-foreground">
                    /
                  </span>
                  <a className={TARGET} href={portfolioBoardHref()}>
                    board
                  </a>
                </>
              ) : null}
            </nav>
            <Presence
              as="span"
              kind="fade"
              shouldCollapse={false}
              isVisible={who !== undefined}
              className="text-muted-foreground"
            >
              {who}
            </Presence>
          </div>
          {repository && section ? (
            <SegmentedNav aria-label="Repository views">
              <SegmentedNavLink
                className={TARGET}
                href={repoBoardHref(repository)}
                isCurrent={section === "board"}
              >
                Board
              </SegmentedNavLink>
              <SegmentedNavLink
                className={TARGET}
                href={repositoryHref(repository)}
                isCurrent={section === "briefs"}
              >
                Briefs
              </SegmentedNavLink>
              <SegmentedNavLink
                className={TARGET}
                href={specsHref(repository)}
                isCurrent={section === "specs"}
              >
                Specs
              </SegmentedNavLink>
              <SegmentedNavLink
                className={TARGET}
                href={scenariosHref(repository)}
                isCurrent={section === "scenarios"}
              >
                Scenarios
              </SegmentedNavLink>
            </SegmentedNav>
          ) : null}
        </header>
        <main id="main" tabIndex={-1} className="outline-none">
          {/* The loading shape and the page cross in one cell. The page takes its whole height at once, so that a
              place on it can be gone to while it is still fading in. */}
          <div className="grid">
            <Presence
              kind="fade"
              shouldCollapse={false}
              isVisible={view === "loading"}
              className={IN_ONE_CELL}
            >
              {view === "loading" ? children : null}
            </Presence>
            <Presence
              kind="fade"
              shouldCollapse={false}
              isVisible={view !== "loading"}
              className={IN_ONE_CELL}
            >
              <Swap view={view}>
                <div className="flex flex-col gap-4">{children}</div>
              </Swap>
            </Presence>
          </div>
        </main>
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
  return (
    <Presence kind="fade" shouldCollapse={false} isVisible={isLong}>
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
    </Presence>
  );
}

const FAILURE_KINDS: Record<number, ErrorStateKind> = { 403: "forbidden", 404: "unknown-id" };

/** A page whose content the server did not give: what happened, and the way on. */
function Unreadable({ route, status, message }: { route: Route; status: number; message: string }) {
  const signedOut = status === 401;
  // what is not there, or not the person's to see, is left by way of the list above it
  const absent = status === 403 || status === 404;
  const noBrief = status === 404 && route.page === "change";
  const noSpec = status === 404 && route.page === "spec";
  let back: ErrorStateBack | undefined;
  if (absent && route.page === "change")
    back = { href: repositoryHref(route.repository), label: "All briefs" };
  else if (absent && route.page === "spec")
    back = { href: specsHref(route.repository), label: "All specs" };
  else if (
    absent &&
    (route.page === "briefs" ||
      route.page === "repo-board" ||
      route.page === "specs" ||
      route.page === "scenarios")
  )
    back = { href: "/web/", label: "All repositories" };
  return (
    <ErrorState
      size="page"
      kind={FAILURE_KINDS[status] ?? "failed"}
      title={
        signedOut
          ? message
          : noBrief
            ? "There is no such brief"
            : noSpec
              ? "There is no such spec"
              : undefined
      }
      description={noBrief || noSpec ? "It may have been renamed or removed." : undefined}
      details={signedOut ? undefined : { message }}
      back={back}
      onRetry={openAgain}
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
      // the same page stays, updated in place
      setContent((held) => (held?.page === "change" ? { ...held, change } : held));
    } catch (error) {
      setContent((held) =>
        held?.page === "change" ? { ...held, change: approvedBy(held.change, me.name) } : held,
      );
      throw error;
    }
  }, [route, me]);

  // the version the server holds now takes this one's place, with what differs from it marked
  const onRead = useCallback(async () => {
    if (route.page !== "change") return;
    const change = await readChange(route.repository, route.change);
    setContent((held) =>
      held?.page === "change"
        ? { ...held, change, before: held.change.brief.sections, reads: (held.reads ?? 0) + 1 }
        : held,
    );
  }, [route]);

  useEffect(() => {
    if (content) document.body.dataset.status = "ready";
    else if (failure) document.body.dataset.status = "error";
    if (content?.page === "change")
      document.title = `${content.change.title ?? content.change.change} · canon`;
    else if (content?.page === "portfolio-board") document.title = "Board · canon";
    else if (content?.page === "repo-board")
      document.title = `Board · ${content.repository} · canon`;
    else if (content?.page === "specs") document.title = `Specs · ${content.repository} · canon`;
    else if (content?.page === "spec") document.title = `${content.spec.path} · canon`;
    else if (content?.page === "scenarios")
      document.title = `Scenarios · ${content.repository} · canon`;
  }, [content, failure]);
  const arrived = content !== undefined;
  useEffect(() => {
    if (arrived) returnToApproval();
  }, [arrived]);

  let page: ReactNode = <Loading route={route} />;
  let view = "loading";
  if (failure) {
    page = <Unreadable route={route} {...failure} />;
    view = "error";
  } else if (content && me) {
    view = content.page === "change" ? `change-${content.reads ?? 0}` : "content";
    if (content.page === "home") page = <Repositories repositories={me.repositories} />;
    else if (content.page === "portfolio-board")
      page = <PortfolioBoardPage initial={content.board} />;
    else if (content.page === "repo-board")
      page = <RepoBoardPage repository={content.repository} initial={content.board} />;
    else if (content.page === "briefs")
      page = <Briefs repository={content.repository} me={me} list={content.list} />;
    else if (content.page === "specs")
      page = <SpecsList repository={content.repository} list={content.list} />;
    else if (content.page === "spec")
      page = <SpecReader repository={content.repository} spec={content.spec} />;
    else if (content.page === "scenarios")
      page = <ScenariosPage repository={content.repository} ledger={content.ledger} />;
    else if (content.page === "change")
      page = (
        <ChangePage
          repository={content.repository}
          me={me}
          change={content.change}
          before={content.before}
          onApproved={onApproved}
          onRead={onRead}
        />
      );
    else page = <ErrorState size="page" kind="not-found" />;
  }

  return (
    <Frame
      view={view}
      who={me ? (me.email ?? me.name) : (sessionStorage.getItem(WHO) ?? undefined)}
      repository={
        route.page === "home" || route.page === "portfolio-board" || route.page === "none"
          ? undefined
          : route.repository
      }
      section={sectionOf(route)}
      isPortfolioBoard={route.page === "portfolio-board"}
    >
      {page}
    </Frame>
  );
}

mountPage(<Web route={routeOf(window.location.pathname)} />);
