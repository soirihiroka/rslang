#include "core/slang-io.h"

#include <algorithm>
#include <iostream>
#include <set>
#include <string>
#include <sys/stat.h>
#include <unistd.h>
#include <vector>

using namespace Slang;

void writeHex(UnownedStringSlice bytes);

namespace
{
void writeField(String const& value)
{
    writeHex(value.getUnownedSlice());
    std::cout << ':';
}

void printPaths()
{
    for (const char* input : {
             "",
             "/",
             "//",
             "///",
             "./",
             ".",
             "..",
             "a/../",
             "a..",
             "a.",
             "a:b",
             "C:",
             "C:/",
             "C://",
             "C:\\a\\sub\\..\\file.ext",
             "a:/what/.././../is/./../this/./",
             "/a/..",
             "/..",
             "./../",
             "/file",
             "parent.ext/child",
             ".hidden",
             "a//b/..//",
             "a\\b//c/",
         })
    {
        const String path(input);
        writeField(Path::getFileName(path));
        writeField(Path::getParentDirectory(path));
        writeField(Path::getFileNameWithoutExt(path));
        writeField(Path::getPathWithoutExt(path));
        writeField(Path::replaceExt(path, "new"));
        auto ext = Path::getPathExt(path.getUnownedSlice());
        std::cout << (ext.begin() != nullptr) << ':';
        writeHex(ext);
        std::cout << ':' << Path::hasPath(path) << ':' << Path::isAbsolute(path) << ':'
                  << Path::hasRelativeElement(path) << ':';
        List<UnownedStringSlice> parts;
        Path::split(path.getUnownedSlice(), parts);
        std::cout << parts.getCount() << ':';
        for (auto part : parts)
        {
            writeHex(part);
            std::cout << ',';
        }
        std::cout << ':';
        writeField(Path::simplify(path));
        for (auto style :
             {Path::Normal, Path::AbsoluteOnly, Path::NoRoot, Path::AbsoluteOnlyAndNoRoot})
        {
            StringBuilder out;
            out << "$";
            std::cout << Path::simplify(path, style, out) << ':';
            writeHex(out.getUnownedSlice());
            std::cout << ':';
        }
        writeHex(Path::combine(path, "new", "file").getUnownedSlice());
        std::cout << '\n';
    }
}

void printUris()
{
    for (const char* input : {
             "file://path%20name",
             "file://%20",
             "file://a%20?x=1",
             "file://path%",
             "file://path%2",
             "file://path%2g",
             "file://path%g0",
             "file://path%gg",
             "file://path%2?x=1",
             "http://hi%80%FF",
             "https:///C:%5Cdir/file",
             "http://a%00b",
             "x?y://data",
             "no-protocol",
             "file://",
         })
    {
        auto uri = URI::fromString(UnownedStringSlice(input));
        std::cout << uri.isLocalFile() << ':';
        writeHex(uri.getProtocol().getUnownedSlice());
        std::cout << ':';
        writeHex(uri.getPath().getUnownedSlice());
        std::cout << '\n';
    }
    const char hiddenSeparator[] = "prefix\0file://name";
    const char embeddedNull[] = "file://x\0tail";
    for (auto uri :
         {URI::fromString(toSlice(hiddenSeparator)), URI::fromString(toSlice(embeddedNull))})
    {
        writeHex(uri.getProtocol().getUnownedSlice());
        std::cout << ':';
        writeHex(uri.getPath().getUnownedSlice());
        std::cout << '\n';
    }
    const char local[] =
        {'C', ':', '\\', 'f', 'o', 'o', ' ', '\t', '%', '/', char(0x80), char(0xff)};
    const char first[] = {'x', 0, 'a'};
    const char second[] = {'x', 0, 'b'};
    std::cout << (URI::fromString(UnownedStringSlice(first, first + sizeof(first))) ==
                  URI::fromString(UnownedStringSlice(second, second + sizeof(second))))
              << '\n';
    auto uri = URI::fromLocalFilePath(UnownedStringSlice(local, local + sizeof(local)));
    writeField(uri.uri);
    writeHex(uri.getPath().getUnownedSlice());
    std::cout << '\n';
}

struct ListVisitor : Path::Visitor
{
    std::vector<std::pair<std::string, Path::Type>> entries;

    void accept(Path::Type type, const UnownedStringSlice& name) override
    {
        entries.emplace_back(std::string(name.begin(), name.end()), type);
    }

    void write()
    {
        std::sort(entries.begin(), entries.end());
        for (const auto& [name, type] : entries)
        {
            std::cout << int(type) << ':';
            writeHex(UnownedStringSlice(name.data(), name.data() + name.size()));
            std::cout << ',';
        }
        std::cout << '\n';
    }
};

void printFileType(const String& path)
{
    auto type = SlangPathType(99);
    const auto status = Path::getPathType(path, &type);
    std::cout << status << ':' << int(type) << '\n';
}

void printFiles(const char* executable, const String& root)
{
    const auto nested = Path::combine(root, "dir", "child");
    const auto plain = Path::combine(root, "dir", "plain.txt");
    const auto textPath = Path::combine(root, "dir", "text");
    const auto link = Path::combine(root, "link");
    const auto missing = Path::combine(root, "missing");
    const auto missingLink = Path::combine(root, "dir", "missing.txt");
    const auto fifo = Path::combine(root, "dir", "pipe.txt");
    const auto textLink = Path::combine(root, "dir", "linked.txt");
    const char content[] = "\xef\xbb\xbf"
                           "first\r\nsecond\rthird\n";
    std::cout << Path::createDirectoryRecursive(nested) << ':'
              << Path::createDirectoryRecursive(nested) << ':' << Path::createDirectory(nested)
              << ':' << File::writeAllBytes(plain, content, sizeof(content) - 1) << ':'
              << Path::createDirectoryRecursive(Path::combine(plain, "child")) << '\n';

    std::cout << File::exists(plain) << ':' << File::exists(missing) << ':'
              << File::makeExecutable(plain) << ':';
    struct stat info;
    std::cout << (::stat(plain.getBuffer(), &info) == 0 && (info.st_mode & S_IXUSR)) << '\n';

    String read("$");
    std::cout << File::readAllText(missing, read) << ':';
    writeField(read);
    std::cout << File::readAllText(plain, read) << ':';
    writeHex(read.getUnownedSlice());
    std::cout << '\n';
    List<uint8_t> bytes;
    std::cout << File::readAllBytes(plain, bytes) << ':';
    writeHex(UnownedStringSlice((const char*)bytes.getBuffer(), bytes.getCount()));
    std::cout << ':';
    ScopedAllocation memory;
    std::cout << File::readAllBytes(plain, memory) << ':';
    writeHex(UnownedStringSlice((const char*)memory.getData(), memory.getSizeInBytes()));
    std::cout << ':' << int(((const unsigned char*)memory.getData())[memory.getSizeInBytes()])
              << ':' << File::writeAllTextIfChanged(plain, read.getUnownedSlice()) << ':'
              << File::readAllBytes(plain, bytes) << ':';
    writeHex(UnownedStringSlice((const char*)bytes.getBuffer(), bytes.getCount()));
    std::cout << '\n';

    const char sample[] = {'A', '\r', 'B', '\r', '\n', 'C', '\n', 'D', '\0', 'E'};
    const String text(UnownedStringSlice(sample, sample + sizeof(sample)));
    std::cout << File::writeAllText(textPath, text) << ':' << File::readAllBytes(textPath, bytes)
              << ':';
    writeHex(UnownedStringSlice((const char*)bytes.getBuffer(), bytes.getCount()));
    std::cout << ':' << File::writeNativeText(textPath, "", 0) << ':'
              << File::readAllBytes(textPath, bytes) << ':' << bytes.getCount() << '\n';

    std::cout << ::symlink("dir", link.getBuffer()) << ':'
              << ::symlink("nowhere", missingLink.getBuffer()) << ':'
              << ::mkfifo(fifo.getBuffer(), 0600) << ':'
              << ::symlink("plain.txt", textLink.getBuffer()) << '\n';
    for (auto* path : {&nested, &plain, &missing, &link, &missingLink, &fifo, &textLink})
        printFileType(*path);

    ListVisitor visitor;
    const auto searchPath = Path::combine(root, "dir");
    std::cout << Path::find(searchPath, "*.txt", &visitor) << ':';
    visitor.write();
    visitor.entries.clear();
    std::cout << Path::find(searchPath, nullptr, &visitor) << ':';
    visitor.write();
    std::cout << Path::find(missing, nullptr, &visitor) << '\n';

    const String backslash = Path::combine(root, "literal\\");
    std::cout << Path::createDirectory(backslash) << ':'
              << File::writeAllBytes(backslash + "/plain", "", 0) << ':';
    visitor.entries.clear();
    std::cout << Path::find(backslash, nullptr, &visitor) << ':';
    visitor.write();
    std::cout << Path::removeNonEmpty(backslash) << '\n';

    String canonical("$");
    std::cout << Path::getCanonical(missing, canonical) << ':';
    writeField(canonical);
    std::cout << Path::getCanonical(link, canonical) << ':' << (canonical == searchPath) << ':'
              << Path::equals(link, searchPath) << ':' << (Path::getCurrentPath().getLength() > 0)
              << ':' << (Path::getExecutablePath() == executable) << '\n';
    for (const auto& [base, path] : std::vector<std::pair<String, String>>{
             {nested, plain},
             {searchPath, Path::combine(link, "child/../new.slang")},
             {Path::combine(link, "future/dir"),
              Path::combine(searchPath, "future/src/file.slang")},
             {searchPath, searchPath},
             {searchPath, Path::combine(searchPath, "missing/")},
             {searchPath, Path::combine(searchPath, "missing/child/..")},
             {searchPath, Path::combine(searchPath, "missing/.")},
             {"nonexistent/dir", "nonexistent/src/file"},
             {"nonexistent/dir", "./nonexistent/src/file"},
             {"D:\\cache", "C:\\src\\module.slang"},
         })
    {
        writeHex(Path::getRelativePath(base, path).getUnownedSlice());
        std::cout << '\n';
    }

    std::cout << Path::remove(searchPath) << ':' << Path::removeNonEmpty(searchPath) << ':'
              << File::exists(searchPath) << ':' << Path::removeNonEmpty(missing) << ':'
              << File::remove(link) << ':' << File::remove(link) << '\n';
}

void printTemporaryAndLocks(const String& root)
{
    std::set<std::string> files;
    for (int i = 0; i < 3; ++i)
    {
        String file;
        const auto status = File::generateTemporary(toSlice("rslang-io"), file);
        const auto fresh = files.insert(file.getBuffer()).second;
        std::cout << status << ':' << File::exists(file) << ':' << fresh << ':'
                  << File::remove(file) << ':' << File::exists(file) << '\n';
    }

    auto path = Path::combine(root, "lock");
    LockFile first, second;
    std::cout << first.isOpen() << ':' << first.tryLock() << ':' << first.open(path) << ':'
              << second.open(path) << ':' << first.lock() << ':'
              << second.tryLock(LockFile::LockType::Shared) << ':' << second.tryLock() << ':'
              << first.unlock() << ':' << second.tryLock(LockFile::LockType::Shared) << ':'
              << first.tryLock(LockFile::LockType::Shared) << ':' << first.unlock() << ':'
              << second.unlock() << ':';
    {
        LockFileGuard guard(first);
        std::cout << second.tryLock() << ':';
    }
    std::cout << second.tryLock() << ':' << second.unlock() << ':';
    first.close();
    second.close();
    std::cout << first.isOpen() << ':' << second.isOpen() << ':' << File::remove(path) << '\n';
}
} // namespace

void printIoCases(const char* executable, const char* root)
{
    printPaths();
    printUris();
    printFiles(executable, String(root));
    printTemporaryAndLocks(String(root));
}
