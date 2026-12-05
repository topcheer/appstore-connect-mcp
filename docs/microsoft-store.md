# Microsoft Store server (`msstore-mcp`)

The Rust core serves the **Microsoft Store submission API** of Partner Center
(`https://manage.devcenter.microsoft.com/v1.0/my`) as the binary `msstore-mcp`, with the
same four MCP tools, prompts and Agent Skills as the Apple and Google Play servers.

| | |
|---|---|
| Catalog | `rust/msstore-tools.json` - 32 curated operations (see below), hand-written because Microsoft publishes no machine-readable OpenAPI for this API |
| Knowledge | `src/msstore-recipes.json` -> `rust/msstore-recipes.json` + `skills/msstore-*` (via `scripts/build-skills.mjs`) |
| Code | `rust/src/msstore/` - `auth.rs` (Azure AD client credentials + token cache), `http.rs` (transport, retry, archive upload), `demo.rs` (fixture world), `error.rs` (error normalisation + hints) |
| Rehearsals | `scripts/msstore-e2e.py` (demo mode over stdio), `scripts/msstore-mock-e2e.py` (live transport against a local mock) |

## Operations (32)

- `applications_list`, `applications_get`, `applications_listflights`, `applications_listinappproducts`
- `applications_submissions_create / _get / _update / _commit / _status / _delete / _uploadarchive / _pricetiers`
- `flights_create / _get / _update / _delete`
- `flights_submissions_create / _get / _update / _commit / _status / _delete`
- `inappproducts_create / _list / _get / _update / _delete`
- `inappproducts_submissions_create / _get / _update / _commit / _status / _delete`

Not covered (use Partner Center): creating the app itself, listing/in-app product bulk operations,
Store-managed consumables, mandatory-update apps, pricing for Pricing Version 2 products.

## The submission model

Every change goes through a **submission** (app, flight or add-on):

1. `*_submissions_create` returns an editable **copy of the last published submission** (or a
   template for a never-published product) with status `PendingCommit`, a new `id` and a
   `fileUploadUrl`. Only one pending submission may exist per parent (409 `InvalidState`).
2. Packages, listing images and trailers travel in **one ZIP** PUT to the `fileUploadUrl`:
   `applications_submissions_uploadarchive` with `sasUrl` (the `fileUploadUrl`) and `filePath`
   (absolute, under `MSSTORE_UPLOAD_ROOTS`) or `contentBase64` (<= 20 MiB). The result lists the
   file names it found.
3. `*_submissions_update` (PUT) takes the **whole** resource: list every new file with
   `fileStatus: "PendingUpload"` (`applicationPackages[]`, `flightPackages[]`, listing images,
   trailers). Read-only fields (`id`, `status`, `fileUploadUrl`, `versions`) are ignored.
4. `*_commit` sends it to certification; ask the user first. Afterwards it can only be polled
   (`*_status`: `CommitStarted` -> `PreProcessing` -> `Certification` -> `Publishing` -> `Published`,
   or a `*Failed` state with `statusDetails.errors`), not edited or deleted.

A package listed with `PendingUpload` that is not in the uploaded ZIP fails ingestion with
`MissingFiles`. A submission created through the API must not be edited in Partner Center (and
the other way round), otherwise it becomes unmanageable (409) and must be deleted and recreated.

## Authentication

Azure AD client credentials of an application associated with the Partner Center account
(Account settings > User management > Add Azure AD application) with the Store submission API:

```
POST https://login.microsoftonline.com/{tenant}/oauth2/token
grant_type=client_credentials&client_id=...&client_secret=...&resource=https://manage.devcenter.microsoft.com
```

Tokens live 60 minutes; the server refreshes 10 minutes early, re-mints once on a 401 and
retries 429/5xx with backoff (at most 3 attempts). `MSSTORE_AUTH_BASE` overrides the authority
(sovereign clouds), `MSSTORE_API_BASE` the API root.

## Recipes (prompts and skills)

`msstore-submit-app`, `msstore-update-listing`, `msstore-gradual-rollout`,
`msstore-manage-flight`, `msstore-create-addon`, `msstore-submission-status`.

## Extending the catalog

Edit the hand-maintained `scripts/generate-tools-msstore.py` (or the JSON directly), then
`python3 scripts/generate-tools-msstore.py && npm run build:skills`; the build fails if a
recipe references an operation that does not exist, and `rust/src/data.rs` validates that every
path parameter appears in the path and every body schema reference resolves.
