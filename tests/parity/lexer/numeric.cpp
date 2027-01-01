// Parity inputs for Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "core/slang-math-int-ops.h"
#include "core/slang-random-generator.h"

#include <bit>
#include <cmath>
#include <iostream>
#include <limits>

void writeIntegerCases()
{
    using namespace Slang;
    using T = MathIntType;
    using V = MathIntValue;
    using M = MathIntOps;
    T types[] = {
        T::NullType,
        T::BoolType,
        T::Int8Type,
        T::Int16Type,
        T::Int32Type,
        T::Int64Type,
        T::UInt8Type,
        T::UInt16Type,
        T::UInt32Type,
        T::UInt64Type,
        {1, true},
        {7, true},
        {37, false},
        {63, true}};
    uint64_t inputs[] = {
        0,
        1,
        2,
        7,
        8,
        31,
        32,
        63,
        64,
        127,
        128,
        255,
        256,
        0x7fffffff,
        0x80000000,
        0xabcdef0123456789ull,
        INT64_MAX,
        1ull << 63,
        UINT64_MAX - 1,
        UINT64_MAX};
    auto emit = [](MathIntResult r)
    {
        const auto type = r.value.getType();
        std::cout << int(type.width) << ',' << type.isSigned << ',' << r.value.getUnsignedValue()
                  << ',' << r.flags << '\t';
    };
    for (auto aType : types)
    {
        for (auto raw : inputs)
        {
            auto a = V::constructFromValue(aType, raw);
            std::cout << a.toString().getBuffer() << '\t' << a.hasValue() << a.isZero()
                      << a.isNegative() << a.isPositive() << '\n';
            for (auto bType : {T::Int64Type, T::UInt64Type, T::Int8Type})
            {
                for (auto y : inputs)
                {
                    auto b = V::constructFromValue(bType, y);
                    emit(M::compEql(a, b));
                    emit(M::compNeq(a, b));
                    emit(M::compGeq(a, b));
                    emit(M::compLeq(a, b));
                    emit(M::compGreater(a, b));
                    emit(M::compLess(a, b));
                    emit(M::logicalNot(a));
                    emit(M::logicalAnd(a, b));
                    emit(M::logicalOr(a, b));
                    emit(M::ternaryConditional(a, b, a));
                    emit(M::castToBool(a));
                    std::cout << '\n';
                    for (auto t : {aType, bType, T::UInt8Type, T::Int64Type})
                    {
                        emit(M::cast(t, a));
                        emit(M::add(t, a, b));
                        emit(M::sub(t, a, b));
                        emit(M::mul(t, a, b));
                        emit(M::div(t, a, b));
                        emit(M::rem(t, a, b));
                        emit(M::neg(t, a));
                        emit(M::bitwiseAnd(t, a, b));
                        emit(M::bitwiseOr(t, a, b));
                        emit(M::bitwiseXor(t, a, b));
                        emit(M::bitwiseNot(t, a));
                        emit(M::lsh(t, a, b));
                        emit(M::rsh(t, a, b));
                        std::cout << '\n';
                    }
                }
            }
        }
        if (aType.width)
        {
            const double limit = std::ldexp(1.0, aType.width - int(aType.isSigned));
            const double inf = std::numeric_limits<double>::infinity();
            for (auto value :
                 {0.0,
                  -0.0,
                  0.1,
                  -0.9,
                  -1.5,
                  127.9,
                  255.99,
                  limit,
                  -limit,
                  std::nextafter(limit, 0.0),
                  std::nextafter(-limit, -inf),
                  inf,
                  -inf,
                  std::numeric_limits<double>::quiet_NaN()})
                emit(M::convertFloatValue(aType, value));
            std::cout << '\n';
        }
    }
}

void writeRandomCases()
{
    using namespace Slang;
    Mt19937RandomGenerator initial;
    std::cout << initial.nextInt32() << '\n';
    for (int32_t seed : {0, 1, -1, INT32_MIN, INT32_MAX, 21452})
    {
        RefPtr<RandomGenerator> rng = RandomGenerator::create(seed);
        int32_t batch[623];
        rng->nextInt32s(batch, 623);
        for (auto n : batch)
            std::cout << n << '\n';
        RefPtr<RandomGenerator> copy = rng->clone();
        int32_t more[630];
        copy->nextInt32s(more, 630);
        for (auto n : more)
            std::cout << n << '\t' << rng->nextInt32() << '\n';
        rng->reset(seed);
        for (int n = 0; n < 32; n++)
        {
            std::cout << rng->nextInt64() << '\t' << rng->nextBool() << '\t'
                      << std::bit_cast<uint32_t>(rng->nextUnitFloat32()) << '\t'
                      << rng->nextInt32UpTo(1) << '\t' << rng->nextInt64UpTo(INT64_MAX) << '\t'
                      << rng->nextInt32InRange(INT32_MIN, INT32_MAX) << '\t'
                      << rng->nextUInt32InRange(3, UINT32_MAX) << '\t'
                      << rng->nextInt64InRange(-1000000000000ll, 1234567890123ll) << '\t'
                      << rng->nextInt32InRange(19, 17) << '\t' << rng->nextUInt32InRange(3, 4)
                      << '\t' << rng->nextInt64InRange(6, 6) << '\t' << rng->nextInt32UpTo(77)
                      << '\n';
        }
        for (int offset = 0; offset < 4; offset++)
        {
            for (int size = 0; size <= 19; size++)
            {
                alignas(4) uint8_t data[24] = {};
                rng->nextData(data + offset, size);
                for (auto c : data)
                    std::cout << int(c) << '\t';
                std::cout << rng->nextUInt32() << '\n';
            }
        }
    }
}
