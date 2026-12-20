// search.test.mjs - Regression tests for ranked search (dist/search.ts).
//
// Every query here returned 0 results with the old literal-substring search.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { OpSearch } from "../dist/search.js";

const data = JSON.parse(readFileSync(new URL("../src/tools.json", import.meta.url), "utf-8"));
const knowledge = JSON.parse(readFileSync(new URL("../src/recipes.json", import.meta.url), "utf-8"));
const search = new OpSearch(data, knowledge);

const top = (q, n = 10) => search.search(q).slice(0, n).map((t) => t.name);

test("natural-language queries that used to return 0 now find the operation", () => {
  const cases = [
    ["submit for review", "reviewSubmissions_createInstance"],
    ["submit app for review", "reviewSubmissions_createInstance"],
    ["testflight", "betaGroups_createInstance"],
    ["add tester", "betaTesters_createInstance"],
    ["upload build", "buildUploads_createInstance"],
    ["pricing", "apps_appPricePoints_getToManyRelated"],
    ["replace build", "appStoreVersions_updateInstance"],
    ["promo code", "subscriptionOfferCodes_createInstance"],
    ["sales report", "salesReports_getCollection"],
    ["phased release", "appStoreVersionPhasedReleases_createInstance"],
    ["crash logs", "betaFeedbackCrashSubmissions_getInstance"],
    ["reply to review", "customerReviewResponses_createInstance"],
    ["export compliance", "appEncryptionDeclarations_createInstance"],
    ["invite user", "userInvitations_createInstance"],
  ];
  for (const [query, expected] of cases) {
    const hits = top(query, 15);
    assert.ok(hits.includes(expected), `'${query}' should surface ${expected}; got ${hits.slice(0, 5).join(", ")}`);
  }
});

test("ranking puts the direct resource action before relationship helpers", () => {
  const hits = top("beta tester", 5);
  assert.equal(hits[0], "betaTesters_createInstance");
  assert.ok(!hits.some((h) => /Relationship$/.test(h)), hits.join(", "));
  const r = top("review submission create", 5);
  assert.equal(r[0], "reviewSubmissions_createInstance");
});

test("intent phrases pin the semantically right operation", () => {
  assert.equal(top("replace build", 5)[0], "appStoreVersions_updateInstance");
  assert.equal(top("submit app for review", 5)[0], "reviewSubmissions_createInstance");
  assert.equal(top("release now")[0], "appStoreVersionReleaseRequests_createInstance");
});

test("relatedRecipes points at the task recipe for a query", () => {
  assert.ok(search.relatedRecipes("replace build").includes("replace-build-on-version"));
  assert.ok(search.relatedRecipes("submit for review").includes("submit-for-review"));
  assert.ok(search.relatedRecipes("testflight external testers").includes("testflight-distribute"));
});

test("capability queries point at the capability recipe and operations", () => {
  for (const q of ["sign in with apple", "enable app capability", "icloud", "push notifications", "app groups", "data protection", "bundle id capability"]) {
    assert.ok(search.relatedRecipes(q).includes("enable-app-capability"), `${q} -> ${search.relatedRecipes(q).join(", ")}`);
  }
  assert.ok(top("sign in with apple", 5).includes("bundleIdCapabilities_createInstance"), top("sign in with apple", 5).join(", "));
  assert.equal(top("enable capability", 5)[0], "bundleIdCapabilities_createInstance", top("enable capability", 5).join(", "));
});

test("portal-only queries point at the portal-only recipe", () => {
  for (const q of ["create app record", "delete app record", "transfer app", "app privacy", "api key", "paid apps agreement", "sandbox tester", "services id", "reply to app review", "shared secret", "developer id installer"]) {
    assert.ok(search.relatedRecipes(q).includes("portal-only-setup"), `${q} -> ${search.relatedRecipes(q).join(", ")}`);
  }
  // Retention messages left the portal-only list with API 4.6.1 (34 retention operations) - they route to their own recipe now.
  assert.ok(search.relatedRecipes("retention messages").includes("retention-messaging"), `retention messages -> ${search.relatedRecipes("retention messages").join(", ")}`);
  assert.equal(search.relatedRecipes("create app record")[0], "portal-only-setup", search.relatedRecipes("create app record").join(", "));
  assert.equal(top("create app record", 5)[0], "apps_getCollection", top("create app record", 5).join(", "));
  assert.equal(top("create in app purchase", 5)[0], "inAppPurchasesV2_createInstance", top("create in app purchase", 5).join(", "));
  // Same tie-break as the Rust port: most hits first, then id order.
  assert.equal(search.relatedRecipes("create in app purchase")[0], "create-iap", search.relatedRecipes("create in app purchase").join(", "));
});

test("single overloaded word no longer floods: 'app' ranks canonical ops first", () => {
  const hits = top("app", 8);
  assert.ok(hits[0].startsWith("apps_"), hits.join(", "));
  assert.ok(hits.length <= 8);
});

test("category and method filters combine with ranking", () => {
  const hits = search.search("tester", "BetaTesters", "POST").map((t) => t.name);
  assert.equal(hits[0], "betaTesters_createInstance");
  assert.ok(hits.every((h) => /betaTester/.test(h)));
});

test("no-match returns empty instead of throwing", () => {
  assert.deepEqual(search.search("zzzqqqxyz"), []);
});

test("tokenize splits camelCase and snake_case", async () => {
  const { tokenize } = await import("../dist/search.js");
  assert.deepEqual(tokenize("appStoreVersions_getToManyRelated"), ["app", "store", "versions", "get", "to", "many", "related"]);
});
