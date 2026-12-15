#ifndef REIMU_MOBILE_H
#define REIMU_MOBILE_H
#ifdef __cplusplus
extern "C" {
#endif
char *reimu_mobile_request(const char *request_json);
void reimu_mobile_free(char *result);
#ifdef __cplusplus
}
#endif
#endif
