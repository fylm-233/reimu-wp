#include "napi/native_api.h"
#include "reimu_mobile.h"
#include <string>
static napi_value Request(napi_env env,napi_callback_info info){
 size_t argc=1; napi_value args[1];napi_get_cb_info(env,info,&argc,args,nullptr,nullptr);
 if(argc!=1){napi_throw_type_error(env,nullptr,"Expected one JSON string");return nullptr;}
 size_t size=0;if(napi_get_value_string_utf8(env,args[0],nullptr,0,&size)!=napi_ok||size>2*1024*1024){napi_throw_type_error(env,nullptr,"Invalid or oversized request");return nullptr;}
 std::string input(size+1,'\0');napi_get_value_string_utf8(env,args[0],input.data(),input.size(),&size);
 char* output=reimu_mobile_request(input.c_str());napi_value result;
 napi_create_string_utf8(env,output,NAPI_AUTO_LENGTH,&result);reimu_mobile_free(output);return result;
}
static napi_value Init(napi_env env,napi_value exports){napi_property_descriptor properties[]={{"request",nullptr,Request,nullptr,nullptr,nullptr,napi_default,nullptr}};napi_define_properties(env,exports,1,properties);return exports;}
static napi_module module={1,0,nullptr,Init,"reimu_native",nullptr,{0}};
extern "C" __attribute__((constructor)) void Register(){napi_module_register(&module);}
