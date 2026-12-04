---
name: gplay-reply-to-reviews
description: "Use when the user wants to answer reviews (reply to reviews, respond to feedback, review replies). Chains reviews_list -> reviews_get -> reviews_reply."
license: "MIT"
compatibility: "Requires the play-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "google-play-mcp"
---
# Reply to user reviews

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation; `_body` is the JSON body, `filePath` (or `_file`) uploads a file, collections page with `pageToken`/`token`, and dangerous operations need `confirm: true`. Responses are plain JSON: ids come from the body (editId, versionCode, reviewId...).

## Inputs

- `package` (required): Package name.
- `reply` (optional): Reply text (HTML allowed).
- `review_id` (optional): Review id when replying to one specific review.

## Steps

1. List reviews: `reviews_list` with packageName=<package>, `maxResults`=100, `token` from the previous page's `tokenPagination.nextPageToken`. Each review has `reviewId`, `authorName`, `starRating`, `comments[].userComment.text` and `comments[].developerComment` when already answered. Filter by stars on the client side (the API's `stars`/`rating` parameters are deprecated and not exposed).
2. Read one: `reviews_get` with packageName=<package>, reviewId=<review_id> (add `translation`=<language> to get a machine translation).
3. Reply: `reviews_reply` with packageName=<package>, reviewId=<review_id> and `_body` { replyText: <reply> }. A second reply overwrites the first; the reply is public under the developer name.
4. The reply appears in `comments[].developerComment.lastModified`; unanswered reviews are the ones without a developerComment.

## Pitfalls

- Replies must follow the reviews policy - no incentives, no links to other apps; violations can suspend the reply feature.
- reviews_list returns at most a few hundred of the most recent reviews; page through with `token` and filter by `starRating` yourself.
- The reviewer may have changed or deleted the comment since listing; `reviews_get` before replying on old items.
