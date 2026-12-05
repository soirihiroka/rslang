#language SlAnG 2026
#lang 202b
#define INSPECT old   token
#define CALL(args...) args
#define ITEM 18
#define PASTE(x, y) x ## y
#define STR(x) #x
#define A B
#define B A
#define F(x) G(x)
#define G(x) F(x)
#define FROM_STRING "quoted.h"
#define INDIRECTION(x, y) PASTE(x, y)
#define X initial
#define X2 expanded
#if defined ITEM && !defined(UNDEFINED) && __has_feature(hlsl_vk_buffer_pointer)
LIVE FROM_COMMAND_LINE
#else
INACTIVE
#endif
#if 0
#error disabled
#if INVALID / 0
INACTIVE
#endif
#elif (7 & 3 | 4 ^ 2) == 5
BRANCH
#else
ALTERNATE
#endif
PASTE(X, 2) INDIRECTION(X, 2) STR(ITEM 5 + "a")
CALL(1, (2, 3), 4)
CALL()
A F(7)
#warning raw @ diagnostic
#pragma warning (push)
#pragma warning (disable: 15901)
#include FROM_STRING
#include "./sub/../quoted.h"
#include <system.h>
#pragma warning (pop)
#warning visible
#line 500 "mapped\\path.slang"
__LINE__ __FILE__
#line default
__LINE__ __FILE__
