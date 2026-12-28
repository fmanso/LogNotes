#include <lognotes-qt/clipboard_shim.h>

#include <QBuffer>
#include <QClipboard>
#include <QGuiApplication>
#include <QImage>
#include <QMimeData>

rust::Vec<std::uint8_t> lognotes_clipboard_image_png()
{
    rust::Vec<std::uint8_t> out;
    const QClipboard* clipboard = QGuiApplication::clipboard();
    if (!clipboard)
        return out;
    const QMimeData* mime = clipboard->mimeData();
    if (!mime || !mime->hasImage() || mime->hasText())
        return out;
    const QImage image = qvariant_cast<QImage>(mime->imageData());
    if (image.isNull())
        return out;
    QBuffer buffer;
    if (!buffer.open(QIODevice::WriteOnly) || !image.save(&buffer, "PNG"))
        return out;
    const QByteArray png = buffer.data();
    out.reserve(static_cast<std::size_t>(png.size()));
    for (const char byte : png)
        out.push_back(static_cast<std::uint8_t>(byte));
    return out;
}
