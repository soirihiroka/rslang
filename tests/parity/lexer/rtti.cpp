// Pinned Slang 3024065830519bee5e45a13599ee5a6051edd90b.
#include "compiler-core/slang-json-value.h"
#include "core/slang-rtti-util.h"

#include <bit>
#include <iostream>

namespace
{
using namespace Slang;

template<typename T>
const RttiInfo* info()
{
    return GetRttiInfo<T>::get();
}
struct Base
{
    int32_t a;
};
struct Record
{
    Base base;
    float value;
};

void describe(const RttiInfo* ty, bool layout = true)
{
    StringBuilder name;
    RttiInfo::append(ty, name);
    std::cout.write(name.getBuffer(), name.getLength()) << ' ' << int(ty->m_kind) << ' ';
    if (layout)
        std::cout << int(ty->m_alignment) << ' ' << ty->m_size << ' ';
    std::cout << ty->isIntegral() << ty->isFloat() << ty->isBuiltIn() << ty->isNamed() << ' '
              << RttiUtil::canMemCpy(ty) << RttiUtil::canZeroInit(ty) << RttiUtil::hasDtor(ty)
              << RttiUtil::getDefaultTypeFuncs(ty).isValid() << '\n';
}
void value(const RttiInfo* ty, const void* src)
{
    std::cout << std::bit_cast<uint64_t>(RttiUtil::asDouble(ty, src)) << ' '
              << RttiUtil::asBool(ty, src);
    for (auto def : {RttiDefaultValue::Normal, RttiDefaultValue::One, RttiDefaultValue::MinusOne})
        std::cout << RttiUtil::isDefault(def, ty, src);
    std::cout << '\n';
}
template<typename T>
void numeric()
{
    auto* ty = info<T>();
    T dst = {};
    if (ty->isIntegral())
    {
        for (int64_t n :
             {int64_t(0), int64_t(1), int64_t(-1), INT64_MIN, INT64_MAX, int64_t(4294967295)})
        {
            RttiUtil::setInt(n, ty, &dst);
            std::cout << RttiUtil::getInt64(ty, &dst) << ' ';
            value(ty, &dst);
        }
    }
    for (double d : {0., -0., 1., -1., -13.75, 1.00000001, 4294967295.75})
    {
        RttiUtil::setFromDouble(d, ty, &dst);
        value(ty, &dst);
    }
}
void arrays(const RttiInfo* ty)
{
    RttiTypeFuncsMap map;
    Record source[] = {{{-1}, 1}, {{2}, 3}, {{-1}, -0.25f}};
    Record dest[] = {{{20}, 77}, {{21}, 78}, {{22}, 79}};
    auto show = [&]()
    {
        for (auto& row : dest)
        {
            std::cout << row.base.a << ' ' << std::bit_cast<uint32_t>(row.value) << ' '
                      << RttiUtil::isDefault(RttiDefaultValue::Normal, ty, &row) << '\n';
        }
    };
    RttiUtil::ctorArray(&map, info<int32_t>(), &dest[0].base.a, sizeof(Record), 3);
    show();
    RttiUtil::copyArray(&map, info<float>(), &dest[0].value, &source[0].value, sizeof(Record), 3);
    show();
    RttiUtil::copyArray(&map, ty, dest, source, sizeof(Record), 3);
    RttiUtil::dtorArray(&map, ty, dest, sizeof(Record), 3);
    show();
    auto* list = info<List<int32_t>>();
    const auto funcs = map.getFuncsForType(list);
    List<int32_t> dst;
    for (int count : {5, 2, 3, 0})
    {
        List<int32_t> src;
        for (int i = 0; i < count; ++i)
            src.add(10 * count + i);
        funcs.copyArray(&map, list, &dst, &src, 1);
        std::cout << dst.getCount() << ' ' << dst.getCapacity();
        for (auto x : dst)
            std::cout << ' ' << x;
        std::cout << '\n';
    }
    funcs.dtorArray(&map, list, &dst, 1);
    for (Index count : {Index(-1), Index(0), Index(3), INTPTR_MAX})
    {
        List<int32_t> fresh;
        auto r = RttiUtil::setListCount(&map, info<int32_t>(), &fresh, count);
        std::cout << r << ' ' << fresh.getCount() << ' ' << fresh.getCapacity() << '\n';
        funcs.dtorArray(&map, list, &fresh, 1);
    }
}
} // namespace
void writeRtti()
{
    using namespace Slang;
    Record object{};
    StructRttiBuilder parent(&object.base, "Base", nullptr);
    parent.addField("a", &object.base.a, combine(0, RttiDefaultValue::MinusOne));
    auto base = parent.make();
    StructRttiBuilder child(&object, "Record", &base);
    child.addField(
        "value",
        &object.value,
        combine(StructRttiInfo::Flag::Optional, RttiDefaultValue::One));
    child.ignoreUnknownFields();
    auto record = child.make();
    for (auto* ty :
         {info<int32_t>(),
          info<uint32_t>(),
          info<int64_t>(),
          info<uint64_t>(),
          info<float>(),
          info<double>(),
          info<bool>(),
          info<String>(),
          info<UnownedStringSlice>(),
          info<const float*>(),
          info<RefPtr<int32_t>>(),
          info<int32_t[2][3]>(),
          info<List<String>>(),
          info<List<List<double>>>(),
          info<JSONOptional<int32_t>>(),
          info<JSONOptional<List<int32_t>>>()})
        describe(ty);
    describe(&record);
    describe(info<Dictionary<int32_t, String>>(), false);
    describe(info<JSONValue>(), false);
    numeric<int32_t>();
    numeric<uint32_t>();
    numeric<int64_t>();
    numeric<uint64_t>();
    numeric<float>();
    numeric<double>();
    arrays(&record);
}
