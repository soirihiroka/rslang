// Reads a fossil image with Slang at 3024065830519bee5e45a13599ee5a6051edd90b.
#include "slang/serialization/slang-fossil.h"

#include <iostream>
#include <iterator>
#include <vector>

using namespace Slang;

int readFossilFixture()
{
    const std::vector<char> bytes(
        (std::istreambuf_iterator<char>(std::cin)),
        std::istreambuf_iterator<char>());
    const auto root = Fossil::getRootValue(bytes.data(), bytes.size());
    const auto tuple = Fossil::as<FossilizedRecordVal>(root);
    auto field = [&](Index index) { return Fossil::getAddress(tuple->getField(index)); };
    auto target = [](Fossil::AnyValPtr pointer)
    { return Fossil::as<FossilizedPtr<void>>(pointer)->getTargetValPtr(); };
    auto int32 = [](Fossil::AnyValRef value)
    { return Fossil::as<Fossilized<int32_t>>(Fossil::getAddress(value))->getDataRef().get(); };

    std::cout << sizeof(Fossil::Header) << '\t' << tuple->getFieldCount() << '\n';
    std::cout << Fossil::as<Fossilized<uint64_t>>(field(0))->getDataRef().get() << '\n';

    const auto string = Fossil::as<FossilizedStringObj>(target(field(1)));
    for (const auto byte : string->get())
        std::cout << unsigned(uint8_t(byte)) << '\t';
    std::cout << '\n';

    const auto array = Fossil::as<FossilizedContainerObjBase>(target(field(2)));
    for (Index i = 0; i < array->getElementCount(); ++i)
        std::cout << int32(array->getElement(i)) << '\t';
    std::cout << '\n';

    const auto absent = Fossil::cast<FossilizedOptionalObjBase>(target(field(3)));
    const auto present = Fossil::as<FossilizedOptionalObjBase>(target(field(4)));
    std::cout << unsigned(absent->getKind()) << '\t' << absent->hasValue() << '\t'
              << int32(present->getValue()) << '\n';

    const auto variant = Fossil::as<FossilizedVariantObj>(target(field(5)));
    const auto inner = getVariantContentPtr(variant.getDataPtr());
    std::cout << Fossil::as<Fossilized<bool>>(inner)->getDataRef().get() << '\n';

    const auto dict = Fossil::as<FossilizedContainerObjBase>(target(field(6)));
    const auto pair = Fossil::as<FossilizedRecordVal>(Fossil::getAddress(dict->getElement(0)));
    const auto key = Fossil::as<Fossilized<uint32_t>>(Fossil::getAddress(pair->getField(0)));
    const auto value = Fossil::as<Fossilized<bool>>(Fossil::getAddress(pair->getField(1)));
    std::cout << dict->getElementCount() << '\t' << key->getDataRef().get() << '\t'
              << value->getDataRef().get() << '\n';
    const auto empty = Fossil::cast<FossilizedContainerObjBase>(target(field(7)));
    std::cout << unsigned(empty->getKind()) << '\t' << empty->getElementCount() << '\t'
              << (target(field(8)).getLayout() != nullptr) << '\n';
    return 0;
}
