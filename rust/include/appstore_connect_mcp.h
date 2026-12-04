/*
 * appstore_connect_mcp.h — C ABI of the ASC Hub core (Rust).
 *
 * Every function takes and returns JSON as NUL-terminated UTF-8 strings.
 * Strings returned by asc_* must be released with asc_free(). Functions that
 * may block (network, server start/stop) must be called off the main thread.
 * A panic inside the core is reported as {"ok":false,"error":"..."}.
 */
#ifndef APPSTORE_CONNECT_MCP_H
#define APPSTORE_CONNECT_MCP_H

#ifdef __cplusplus
extern "C" {
#endif

typedef char asc_string;

/* Metadata */
asc_string *asc_version(void);

/* Server lifecycle */
asc_string *asc_server_start(const asc_string *config_json);
asc_string *asc_server_stop(void);
asc_string *asc_server_state(void);

/* Credentials */
asc_string *asc_set_credentials(const asc_string *config_json);
asc_string *asc_clear_credentials(void);
asc_string *asc_take_credentials(void);

/* Telemetry */
asc_string *asc_take_events(void);
asc_string *asc_telemetry_snapshot(const asc_string *opts_json /* nullable */);
asc_string *asc_clear_events(void);

/* Pairing approvals and trusted clients */
asc_string *asc_pending_approvals(void);
asc_string *asc_resolve_approval(const asc_string *decision_json);
asc_string *asc_revoke_client(const asc_string *id_json);
asc_string *asc_set_pairing_mode(const asc_string *mode_json);
asc_string *asc_set_demo(const asc_string *flag_json);

/* Reference: search, operations, recipes */
asc_string *asc_search(const asc_string *input_json /* nullable */);
asc_string *asc_get_operation(const asc_string *id_json);
asc_string *asc_list_recipes(void);
/* Size of the served catalog → {operations, recipes} (follows the active provider) */
asc_string *asc_catalog_stats(void);
asc_string *asc_get_recipe(const asc_string *input_json);

/* Code generation: {lang, id, args?, ids?, helper?} → {code, helper?, helperName?, ext} */
asc_string *asc_codegen(const asc_string *input_json);

/* Next-step suggestions for one app: {id} → {state, suggestions} */
asc_string *asc_suggest(const asc_string *id_json);

/* Google Play: next-step suggestions for one package: {id} → {state, suggestions} */
asc_string *asc_gplay_next_steps(const asc_string *id_json);

/* The account's apps → {apps:[{id,name,bundleId}]} */
asc_string *asc_list_apps(void);

/* Execute one operation from the phone ("Try it") */
asc_string *asc_call_operation(const asc_string *input_json);

/* Release a string returned by any asc_* function. */
void asc_free(asc_string *s);

#ifdef __cplusplus
}
#endif

#endif /* APPSTORE_CONNECT_MCP_H */
