---
name: create-offer-codes
description: "Use when the user wants to create offer codes (promo / one-time-use / custom codes) or win-back offers for a subscription, or offer codes for an in-app purchase."
license: "MIT"
compatibility: "Requires the appstore-connect-mcp MCP server (search_apis, get_tool_details, call_api)."
metadata:
  source: "appstore-connect-mcp"
---
# Create offer codes for subscriptions or in-app purchases

Every operation below is called through the MCP tool `call_api` with `name` = the operation name. Call `get_tool_details(name)` before the first POST/PATCH of each operation. Responses are JSON:API: ids come from `data.id` / `data[].id`.

## Inputs

- `product_id` (required): subscription or inAppPurchase resource id.
- `kind` (required): subscription | iap

## Steps

1. Subscription offer code (compound create - prices are inline): `subscriptionOfferCodes_createInstance` with `_body` = { data: { type: 'subscriptionOfferCodes', attributes: { name, offerEligibility: 'STACK_WITH_INTRO_OFFERS' | 'REPLACE_INTRO_OFFERS', customerEligibilities: any of ['NEW', 'EXISTING', 'EXPIRED'], offerMode: 'FREE_TRIAL' | 'PAY_AS_YOU_GO' | 'PAY_UP_FRONT', duration: 'THREE_DAYS' | 'ONE_WEEK' | 'TWO_WEEKS' | 'ONE_MONTH' | 'TWO_MONTHS' | 'THREE_MONTHS' | 'SIX_MONTHS' | 'ONE_YEAR', numberOfPeriods, targetSubscriptionPlanType: 'MONTHLY' | 'UPFRONT' (optional) }, relationships: { subscription: { data: { type: 'subscriptions', id: '<product_id>' } }, prices: { data: [{ type: 'subscriptionOfferCodePrices', id: '${price1}' }] } } }, included: [{ type: 'subscriptionOfferCodePrices', id: '${price1}', relationships: { territory: { data: { type: 'territories', id: 'USA' } }, subscriptionPricePoint: { data: { type: 'subscriptionPricePoints', id } } } }] }. Both relationships are required; the price resources do NOT exist beforehand - each `included` entry is one territory's price (temporary `${...}` id, referenced from prices.data). Price point ids: `subscriptions_pricePoints_getToManyRelated` with filter[territory]. Record `offerCodeId` = data.id.
2. IAP offer code: `inAppPurchaseOfferCodes_createInstance` with attributes { name, customerEligibilities: any of ['NON_SPENDER', 'ACTIVE_SPENDER', 'CHURNED_SPENDER'] } (both required), relationships { inAppPurchase: { data: { type: 'inAppPurchases', id } }, prices: { data: [{ type: 'inAppPurchaseOfferPrices', id: '${price1}' }] } } and the same kind of `included` entry: { type: 'inAppPurchaseOfferPrices', id: '${price1}', relationships: { territory, pricePoint: { data: { type: 'inAppPurchasePricePoints', id } } } }. Price point ids: `inAppPurchasesV2_pricePoints_getToManyRelated`.
3. Codes for the offer: one-time-use (Apple-generated) `subscriptionOfferCodeOneTimeUseCodes_createInstance` or `inAppPurchaseOfferCodeOneTimeUseCodes_createInstance` (attributes numberOfCodes + expirationDate, both required; relationships.offerCode) - read the codes from `subscriptionOfferCodeOneTimeUseCodes_values_getToOneRelated` / `inAppPurchaseOfferCodeOneTimeUseCodes_values_getToOneRelated`; custom (merchant-defined) `subscriptionOfferCodeCustomCodes_createInstance` / `inAppPurchaseOfferCodeCustomCodes_createInstance` (attributes numberOfCodes AND customCode, both required; expirationDate optional; relationships.offerCode).
4. Win-back offer for a subscription: `winBackOffers_createInstance` - ALL of these attributes are required: referenceName, offerId, duration (same enum as step 1), offerMode, periodCount, priority 'HIGH' | 'NORMAL', startDate (YYYY-MM-DD), customerEligibilityPaidSubscriptionDurationInMonths, customerEligibilityTimeSinceLastSubscribedInMonths { minimum, maximum }; optional endDate, customerEligibilityWaitBetweenOffersInMonths, promotionIntent 'NOT_PROMOTED' | 'USE_AUTO_GENERATED_ASSETS', targetSubscriptionPlanType 'MONTHLY' | 'UPFRONT'. relationships { subscription, prices: { data: [{ type: 'winBackOfferPrices', id: '${price1}' }] } } with `included` [{ type: 'winBackOfferPrices', id: '${price1}' }]. Verify with `subscriptions_winBackOffers_getToManyRelated`.
5. Verify: `subscriptions_offerCodes_getToManyRelated` (path id=subscription) or `inAppPurchasesV2_offerCodes_getToManyRelated` (path id=IAP id - the relationship lives under /v2); prices per code with `subscriptionOfferCodes_prices_getToManyRelated` / `inAppPurchaseOfferCodes_prices_getToManyRelated`. Deactivate a code with `subscriptionOfferCodes_updateInstance` attributes.active=false (PATCH is deactivate-only).

## Pitfalls

- Offer-code prices are created INLINE in the same request (`included` + temporary `${id}` references); there is no create endpoint for subscriptionOfferCodePrices - passing existing subscriptionPrices ids answers 409/422. One included price per territory you want the code to be redeemable in.
- offerId and productId are immutable identifiers; an offer code's name/eligibility can be changed with updateInstance only while it is inactive.
- Spec 4.6.1 enum check (older recipe text was wrong): offerEligibility is STACK_WITH_INTRO_OFFERS | REPLACE_INTRO_OFFERS (not ACTIVE | ALL); customerEligibilities are NEW | EXISTING | EXPIRED (subscriptions) and NON_SPENDER | ACTIVE_SPENDER | CHURNED_SPENDER (IAPs) - there is no WIN_BACK value, win-back is its own resource (step 4); targetSubscriptionPlanType is MONTHLY | UPFRONT (not AUTO_RENEWABLE).
