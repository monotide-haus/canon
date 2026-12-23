import { boot } from "./boot";
import { mountPage, PageFrame } from "./page";
import { PanelsPage } from "./panels-page";
import { loadSnapshot } from "./snapshot";
import { fetchSnapshotStatus } from "./status";

// Started once, outside React: the page only shows what it settles to.
const loading = boot({ fetchSnapshotStatus, loadSnapshot }, window.location.search);

mountPage(
  <PageFrame current="panels">
    <PanelsPage loading={loading} />
  </PageFrame>,
);
