#ifndef LETTAI_MOBILE_FFI_H
#define LETTAI_MOBILE_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Callback invoked by Rust whenever a CoreEvent is emitted.
 * The JSON payload pointer is only valid for the duration of the callback;
 * copy it synchronously if needed across threads.
 */
typedef void (*LettaiEventCallback)(const char *event_json);

/**
 * Platform SecretStore callbacks (iOS Keychain / Android Keystore).
 *
 * Status codes returned by get/set/delete:
 *   0 = Ok
 *   1 = Locked (device locked / biometric required)
 *   2 = Unavailable (keystore unavailable)
 *   3 = Failed (other non-specific storage failure; never return raw OS strings)
 *
 * For get:
 *   On status 0, set *out_value to NULL when key is absent, or to a
 *   heap-allocated NUL-terminated UTF-8 string released via free_str_cb.
 */
typedef int32_t (*LettaiSecretGetCallback)(const char *key, char **out_value);
typedef int32_t (*LettaiSecretSetCallback)(const char *key, const char *value);
typedef int32_t (*LettaiSecretDeleteCallback)(const char *key);
typedef void (*LettaiHostStringFreeCallback)(char *ptr);

/**
 * Binary response returned by lettai_body_fetch for isolated WebView rendering.
 * Release with lettai_body_response_free.
 */
typedef struct LettaiBodyResponse {
    uint16_t status;
    char *mime_type;
    char *csp;
    uint8_t *body_ptr;
    size_t body_len;
} LettaiBodyResponse;

/** Register or clear (NULL) the asynchronous CoreEvent listener. */
void lettai_set_event_listener(LettaiEventCallback callback);

/**
 * Register or clear the host platform SecretStore callbacks.
 * Passing NULL for any callback clears the store and forces lettai_init to fail
 * closed with secretStoreUnavailable.
 */
void lettai_set_secret_store(
    LettaiSecretGetCallback get_cb,
    LettaiSecretSetCallback set_cb,
    LettaiSecretDeleteCallback delete_cb,
    LettaiHostStringFreeCallback free_str_cb
);

/**
 * Install DER-encoded X.509 root CA certificates from the host OS trust store
 * (for example Android X509TrustManager) into lettai-core's platform TLS
 * fallback connector. Returns the number of certificates accepted.
 */
size_t lettai_install_tls_root_certs(
    const uint8_t *const *certs_ptr,
    const size_t *certs_len,
    size_t count
);

/**
 * Initialize (or idempotently reuse for the same canonical data_dir) the
 * mobile LettaiCore host. Returns a newly allocated JSON ApiResult<MobileHostStatus>.
 * Free the returned pointer with lettai_string_free.
 */
char *lettai_init(const char *data_dir);

/**
 * Explicitly shut down the active LettaiCore host, releasing the directory lock,
 * background workers, and open body document tokens.
 * Returns a newly allocated JSON ApiResult<bool>. Free with lettai_string_free.
 */
char *lettai_shutdown(void);

/**
 * Invoke a LettAi command with an optional JSON object payload (NULL defaults to "{}").
 * Returns a newly allocated JSON ApiResult<T>. Free with lettai_string_free.
 */
char *lettai_invoke(const char *command, const char *payload_json);

/** Free a string returned by lettai_init, lettai_shutdown, or lettai_invoke. */
void lettai_string_free(char *ptr);

/**
 * Fetch an isolated email body document or inline/remote image resource by its
 * bound lettai-body://localhost/... or configured HTTP(S) virtual origin URL.
 * Free the returned struct buffers with lettai_body_response_free.
 */
LettaiBodyResponse lettai_body_fetch(const char *url);

/** Release all heap allocations owned by a LettaiBodyResponse. */
void lettai_body_response_free(LettaiBodyResponse response);

#ifdef __cplusplus
}
#endif

#endif /* LETTAI_MOBILE_FFI_H */
