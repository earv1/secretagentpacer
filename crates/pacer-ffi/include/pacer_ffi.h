#ifndef PACER_FFI_H
#define PACER_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct PacerHistoryHandle PacerHistoryHandle;
typedef struct PacerStoreHandle PacerStoreHandle;
typedef struct PacerControllerHandle PacerControllerHandle;

typedef char *(*PacerScriptCallbackFn)(
    void *user_data,
    const char *script_name_utf8,
    const char *args_json_utf8,
    double timeout_seconds
);

typedef void (*PacerHostFreeFn)(char *ptr);

void pacer_string_free(char *ptr);

/* Pure JSON-envelope functions (return {"ok": ...} or {"err": {"kind": "...", "message": "..."}}) */
char *pacer_config_parse(const char *req_json);
char *pacer_config_validate(const char *req_json);
char *pacer_config_encode_pretty(const char *req_json);
char *pacer_config_default(const char *req_json);
char *pacer_config_schema(void);
char *pacer_config_expand_path(const char *req_json);
char *pacer_config_check_secret(const char *req_json);

char *pacer_payload_parse(const char *req_json);
char *pacer_pace_eval(const char *req_json);
char *pacer_break_even_graph(const char *req_json);
char *pacer_break_even_bucket_samples(const char *req_json);
char *pacer_thin_points(const char *req_json);
char *pacer_format(const char *req_json);

char *pacer_onboarding_guidance(const char *req_json);
char *pacer_agent_prompt(const char *req_json);
char *pacer_sample_meter(const char *req_json);
char *pacer_dump_format(const char *req_json);
char *pacer_preset_parse(const char *req_json);

char *pacer_cli_run(const char *req_json);
char *pacer_demo_preview_snapshot(const char *req_json);

/* Opaque UsageHistoryStore handle */
PacerHistoryHandle *pacer_history_new(const char *init_json);
void pacer_history_free(PacerHistoryHandle *handle);
char *pacer_history_call(PacerHistoryHandle *handle, const char *req_json);

/* Opaque MeterStore handle */
PacerStoreHandle *pacer_store_new(
    const char *init_json,
    PacerScriptCallbackFn script_cb,
    PacerHostFreeFn host_free,
    void *script_user_data
);
void pacer_store_free(PacerStoreHandle *handle);
char *pacer_store_apply_config(PacerStoreHandle *handle, const char *req_json);
char *pacer_store_refresh(PacerStoreHandle *handle, const char *req_json);
char *pacer_store_snapshot_state(PacerStoreHandle *handle, const char *req_json);
char *pacer_provider_fetch_once(
    const char *req_json,
    PacerScriptCallbackFn script_cb,
    PacerHostFreeFn host_free,
    void *script_user_data
);

/* Opaque AppController handle (drives ultra-thin macOS shell) */
PacerControllerHandle *pacer_controller_new(
    const char *init_json,
    PacerScriptCallbackFn script_cb,
    PacerHostFreeFn host_free,
    void *script_user_data
);
void pacer_controller_free(PacerControllerHandle *handle);
char *pacer_controller_snapshot(PacerControllerHandle *handle, const char *req_json);
char *pacer_controller_handle_action(PacerControllerHandle *handle, const char *req_json);
char *pacer_controller_refresh(PacerControllerHandle *handle, const char *req_json);
char *pacer_controller_reload_config(PacerControllerHandle *handle, const char *req_json);
char *pacer_controller_set_config_path(PacerControllerHandle *handle, const char *req_json);
char *pacer_controller_set_login_result(PacerControllerHandle *handle, const char *req_json);
char *pacer_controller_clear_banner(PacerControllerHandle *handle, const char *req_json);

#ifdef __cplusplus
}
#endif

#endif /* PACER_FFI_H */
