import fixture from "../../../crates/shared/fixtures/catalog.json" with { type: "json" };
import type { CatalogManifest, CatalogHeader, CatalogOperation, ProviderConfig } from "../src/types";

const manifest: CatalogManifest = fixture.manifest;
const header: CatalogHeader = fixture.header;
const config: ProviderConfig = fixture.config;
const operations: CatalogOperation[] = fixture.operations.map(record => {
  if (record.op === "upsert" && record.title) {
    return { op: "upsert", title_id: record.title_id, title: record.title };
  }
  if (record.op === "delete") return { op: "delete", title_id: record.title_id };
  throw new Error("Invalid operation");
});
if (header.to !== manifest.revision || operations.length !== header.count || !config.origins.kodik_player) {
  throw new Error("Inconsistent catalog example");
}
