#ifndef EVECHAIN_CORE_H
#define EVECHAIN_CORE_H

#ifdef __cplusplus
extern "C" {
#endif

#if defined(_WIN32) || defined(_WIN64)
  #ifdef EVECHAIN_CORE_EXPORTS
    #define EVECHAIN_CORE_API __declspec(dllexport)
  #else
    #define EVECHAIN_CORE_API __declspec(dllimport)
  #endif
#else
  #define EVECHAIN_CORE_API
#endif

#include <stddef.h>

typedef void* evechain_core_handle;

/*
 * Lifecycle
 */
EVECHAIN_CORE_API evechain_core_handle evechain_kernel_init(void);
EVECHAIN_CORE_API void evechain_kernel_free(evechain_core_handle handle);

/*
 * Error handling
 * Returns a null-terminated UTF-8 string owned by Rust.
 * Caller must release it with evechain_kernel_string_free().
 */
EVECHAIN_CORE_API char* evechain_kernel_last_error(evechain_core_handle handle);
EVECHAIN_CORE_API void evechain_kernel_string_free(char* s);

/*
 * Canonical operations
 * Each function accepts a JSON request string and returns a JSON response string.
 * The returned string is owned by Rust and must be freed with evechain_kernel_string_free().
 */
EVECHAIN_CORE_API char* evechain_kernel_validate_event(const char* input_json);
EVECHAIN_CORE_API char* evechain_kernel_submit_event(evechain_core_handle handle, const char* input_json);
EVECHAIN_CORE_API char* evechain_kernel_execute_operation(evechain_core_handle handle, const char* input_json);
EVECHAIN_CORE_API char* evechain_kernel_replay(evechain_core_handle handle);
EVECHAIN_CORE_API char* evechain_kernel_compute_state_root(evechain_core_handle handle);
EVECHAIN_CORE_API char* evechain_kernel_current_state_root(evechain_core_handle handle);
EVECHAIN_CORE_API char* evechain_kernel_verify_record(evechain_core_handle handle, const char* input_json);
EVECHAIN_CORE_API char* evechain_kernel_verify_signature(const char* input_json);

/*
 * Optional helpers
 */
EVECHAIN_CORE_API char* evechain_kernel_origin_create(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_transfer(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_drain(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_project(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_reconstruct(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_certify(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_query_vector(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_query_vectors(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_query_records(evechain_core_handle handle, const char* request_json);
EVECHAIN_CORE_API char* evechain_kernel_query_event_by_hash(evechain_core_handle handle, const char* request_json);

#ifdef __cplusplus
}
#endif

#endif /* EVECHAIN_CORE_H */