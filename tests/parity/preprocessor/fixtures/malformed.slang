#define DUP(a, a) a
#define NOT_LAST(..., tail) tail
#define LEFT_EDGE ## x
#define RIGHT_EDGE x ##
#define BAD_STRINGIZE(x) # unexpected
#define NEED(a, b) a b
#define DOES_NOT_CALL(a) a
DUP(1, 2) NOT_LAST(3, 4) LEFT_EDGE RIGHT_EDGE BAD_STRINGIZE(2)
NEED(1)
DOES_NOT_CALL
#define LEFT RIGHT
#define RIGHT LEFT
LEFT
#elif
#else
#endif
#undef MISSING
#line syntax
#warning this ! isn't macro expanded
#pragma unknown-extra = syntax
#include "not-found.h"

#define RECOVER(x) x
#if 1 + 2 * 3 RECOVER(a,b)(c,d)(* 4) == 25
RECOVERED_NATIVE_BRANCH
#else
OTHER_BRANCH
#endif
